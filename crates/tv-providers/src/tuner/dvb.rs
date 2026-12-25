use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{
    FrontendCaps, Polarisation, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

pub const DTV_FREQUENCY: u32 = 3;
pub const DTV_MODULATION: u32 = 4;
pub const DTV_BANDWIDTH_HZ: u32 = 5;
pub const DTV_INVERSION: u32 = 6;
pub const DTV_SYMBOL_RATE: u32 = 8;
pub const DTV_VOLTAGE: u32 = 10;
pub const DTV_TONE: u32 = 11;
pub const DTV_DELIVERY_SYSTEM: u32 = 17;
pub const DTV_TUNE: u32 = 1;
pub const DTV_CLEAR: u32 = 2;
pub const DTV_STREAM_ID: u32 = 42;

pub const SYS_DVBC_ANNEX_A: u32 = 1;
pub const SYS_DVBT: u32 = 3;
pub const SYS_DVBS: u32 = 5;
pub const SYS_DVBS2: u32 = 6;
pub const SYS_DVBT2: u32 = 16;

pub const LNB_LOW_KHZ: u32 = 9_750_000;
pub const LNB_HIGH_KHZ: u32 = 10_600_000;
pub const LNB_SWITCH_KHZ: u32 = 11_700_000;

pub fn dvb_path_exists() -> bool {
    std::path::Path::new("/dev/dvb").is_dir()
}

pub fn adapters() -> Vec<u32> {
    let Ok(rd) = std::fs::read_dir("/dev/dvb") else {
        return Vec::new();
    };
    let mut v: Vec<u32> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            e.file_name()
                .to_string_lossy()
                .strip_prefix("adapter")
                .and_then(|n| n.parse().ok())
        })
        .collect();
    v.sort_unstable();
    v
}

fn modulation_code(m: &str) -> u32 {
    match m {
        "qpsk" => 0,
        "16qam" => 1,
        "32qam" => 2,
        "64qam" => 3,
        "128qam" => 4,
        "256qam" => 5,
        "8psk" => 9,
        "16apsk" => 10,
        "32apsk" => 11,
        _ => 6,
    }
}

pub fn properties(tune: &Tune) -> Vec<(u32, u32)> {
    let mut p = vec![(DTV_CLEAR, 0)];
    match tune.system {
        System::DvbS | System::DvbS2 => {
            let lo = super::Lnb::Universal.local_oscillator_khz(tune.freq_khz);
            p.push((
                DTV_DELIVERY_SYSTEM,
                if tune.system == System::DvbS2 {
                    SYS_DVBS2
                } else {
                    SYS_DVBS
                },
            ));
            p.push((DTV_FREQUENCY, tune.freq_khz.abs_diff(lo)));
            p.push((DTV_MODULATION, modulation_code(&tune.modulation)));
            p.push((DTV_SYMBOL_RATE, tune.symbol_rate * 1000));
            p.push((DTV_INVERSION, 2));
        }
        System::DvbT | System::DvbT2 => {
            p.push((
                DTV_DELIVERY_SYSTEM,
                if tune.system == System::DvbT2 {
                    SYS_DVBT2
                } else {
                    SYS_DVBT
                },
            ));
            p.push((DTV_FREQUENCY, tune.freq_khz * 1000));
            p.push((DTV_BANDWIDTH_HZ, tune.bandwidth_khz.max(1000) * 1000));
            p.push((DTV_INVERSION, 2));
        }
        System::DvbC => {
            p.push((DTV_DELIVERY_SYSTEM, SYS_DVBC_ANNEX_A));
            p.push((DTV_FREQUENCY, tune.freq_khz * 1000));
            p.push((DTV_MODULATION, modulation_code(&tune.modulation)));
            p.push((DTV_SYMBOL_RATE, tune.symbol_rate * 1000));
            p.push((DTV_INVERSION, 2));
        }
    }
    p.push((DTV_TUNE, 0));
    p
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LnbSetup {
    pub voltage_18v: bool,
    pub tone_22khz: bool,
}

pub fn lnb_for(tune: &Tune) -> Option<LnbSetup> {
    if !matches!(tune.system, System::DvbS | System::DvbS2) {
        return None;
    }
    Some(LnbSetup {
        voltage_18v: matches!(
            tune.pol,
            Some(Polarisation::Horizontal) | Some(Polarisation::Left)
        ),
        tone_22khz: tune.freq_khz >= LNB_SWITCH_KHZ,
    })
}

pub trait Frontend: Send {
    fn caps(&self) -> Vec<System>;
    fn tune(&mut self, props: &[(u32, u32)], lnb: Option<LnbSetup>) -> Result<(), TunerError>;
    fn status(&mut self) -> Result<Reading, TunerError>;
    fn add_pid(&mut self, pid: u16) -> Result<(), TunerError>;
    fn clear_pids(&mut self);
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError>;
}

pub struct LocalDvb {
    frontend: Arc<Mutex<Box<dyn Frontend>>>,
}

impl LocalDvb {
    pub fn with_frontend(f: Box<dyn Frontend>) -> LocalDvb {
        LocalDvb {
            frontend: Arc::new(Mutex::new(f)),
        }
    }

    pub fn open(adapter: u32) -> Result<LocalDvb, TunerError> {
        Ok(LocalDvb::with_frontend(card(adapter)?))
    }

    fn lock_tune(&self, tune: &Tune, pids: &[u16]) -> Result<(), TunerError> {
        let mut f = self.frontend.try_lock().map_err(|_| TunerError::Busy)?;
        f.tune(&properties(tune), lnb_for(tune))?;
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            if f.status()?.locked {
                break;
            }
            if Instant::now() >= deadline {
                return Err(TunerError::NoLock);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        f.clear_pids();
        for p in pids {
            f.add_pid(*p)?;
        }
        Ok(())
    }
}

struct DvbStream {
    frontend: Arc<Mutex<Box<dyn Frontend>>>,
    last: Option<Reading>,
}

impl TsStream for DvbStream {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        let mut f = self.frontend.lock().unwrap();
        if let Ok(s) = f.status() {
            self.last = Some(s);
        }
        f.read(wait)
    }

    fn signal(&self) -> Option<Reading> {
        self.last
    }
}

impl TunerBackend for LocalDvb {
    fn kind(&self) -> &'static str {
        "dvb"
    }

    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        let f = self.frontend.try_lock().map_err(|_| TunerError::Busy)?;
        Ok(FrontendCaps {
            systems: f.caps().into_iter().map(|s| (s, 1)).collect(),
        })
    }

    fn open(&self, tune: &Tune, pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        self.lock_tune(tune, pids)?;
        Ok(Box::new(DvbStream {
            frontend: self.frontend.clone(),
            last: None,
        }))
    }

    fn stream_url(&self, tune: &Tune, pids: &[u16]) -> String {
        let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
            return String::new();
        };
        let url = format!(
            "http://{}/live.ts",
            listener
                .local_addr()
                .map(|a| a.to_string())
                .unwrap_or_default()
        );
        let frontend = self.frontend.clone();
        let tune = tune.clone();
        let pids = pids.to_vec();
        std::thread::spawn(move || {
            let Ok((mut conn, _)) = listener.accept() else {
                return;
            };
            let mut req = [0u8; 1024];
            let _ = conn.read(&mut req);
            {
                let Ok(mut f) = frontend.lock() else { return };
                if f.tune(&properties(&tune), lnb_for(&tune)).is_err() {
                    return;
                }
                f.clear_pids();
                for p in &pids {
                    let _ = f.add_pid(*p);
                }
            }
            let head = "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nConnection: close\r\n\r\n";
            if conn.write_all(head.as_bytes()).is_err() {
                return;
            }
            loop {
                let chunk = {
                    let Ok(mut f) = frontend.lock() else { return };
                    f.read(Duration::from_millis(500))
                };
                match chunk {
                    Ok(c) if conn.write_all(&c).is_err() => return,
                    Err(TunerError::Timeout) | Ok(_) => {}
                    Err(_) => return,
                }
            }
        });
        url
    }
}

#[cfg(unix)]
fn card(adapter: u32) -> Result<Box<dyn Frontend>, TunerError> {
    Ok(Box::new(sys::Device::open(adapter)?))
}

#[cfg(not(unix))]
fn card(_adapter: u32) -> Result<Box<dyn Frontend>, TunerError> {
    Err(TunerError::Unreachable(
        "a DVB card needs the Linux DVB interface, which this system does not have".into(),
    ))
}

#[cfg(unix)]
mod sys {
    #![allow(unsafe_code)]

    use std::fs::{File, OpenOptions};
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::Duration;

    use super::{Frontend, LnbSetup};
    use crate::tuner::{Reading, System, TunerError};

    const FE_READ_STATUS: libc::c_ulong = 0x8004_6f45;
    const FE_READ_SIGNAL_STRENGTH: libc::c_ulong = 0x8002_6f47;
    const FE_READ_SNR: libc::c_ulong = 0x8002_6f48;
    const FE_SET_PROPERTY: libc::c_ulong = 0x4010_6f52;
    const FE_SET_TONE: libc::c_ulong = 0x0000_6f42;
    const FE_SET_VOLTAGE: libc::c_ulong = 0x0000_6f43;
    const DMX_SET_PES_FILTER: libc::c_ulong = 0x4014_6f2c;
    const DMX_SET_BUFFER_SIZE: libc::c_ulong = 0x0000_6f2d;
    const FE_HAS_LOCK: u32 = 0x10;

    #[repr(C, packed)]
    #[derive(Clone, Copy)]
    struct Property {
        cmd: u32,
        reserved: [u32; 3],
        data: u32,
        pad: [u8; 52],
        result: i32,
    }

    #[repr(C)]
    struct Properties {
        num: u32,
        props: *const Property,
    }

    #[repr(C)]
    struct PesFilter {
        pid: u16,
        input: u32,
        output: u32,
        pes_type: u32,
        flags: u32,
    }

    pub struct Device {
        fe: File,
        adapter: u32,
        dvr: File,
        demux: Vec<File>,
    }

    fn open_rw(path: &str, nonblock: bool) -> Result<File, TunerError> {
        let mut o = OpenOptions::new();
        o.read(true).write(true);
        if nonblock {
            o.custom_flags(libc::O_NONBLOCK);
        }
        o.open(path).map_err(|e| match e.raw_os_error() {
            Some(libc::EBUSY) => TunerError::Busy,
            _ => TunerError::Unreachable(format!("{path}: {e}")),
        })
    }

    impl Device {
        pub fn open(adapter: u32) -> Result<Device, TunerError> {
            let fe = open_rw(&format!("/dev/dvb/adapter{adapter}/frontend0"), true)?;
            let dvr = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(format!("/dev/dvb/adapter{adapter}/dvr0"))
                .map_err(|e| TunerError::Unreachable(e.to_string()))?;
            Ok(Device {
                fe,
                adapter,
                dvr,
                demux: Vec::new(),
            })
        }
    }

    impl Frontend for Device {
        fn caps(&self) -> Vec<System> {
            vec![
                System::DvbT,
                System::DvbT2,
                System::DvbC,
                System::DvbS,
                System::DvbS2,
            ]
        }

        fn tune(&mut self, props: &[(u32, u32)], lnb: Option<LnbSetup>) -> Result<(), TunerError> {
            if let Some(l) = lnb {
                let fd = self.fe.as_raw_fd();
                let volt = if l.voltage_18v { 1 } else { 0 };
                let tone = if l.tone_22khz { 0 } else { 1 };
                unsafe {
                    libc::ioctl(fd, FE_SET_VOLTAGE as _, volt);
                    libc::ioctl(fd, FE_SET_TONE as _, tone);
                }
            }
            let list: Vec<Property> = props
                .iter()
                .map(|(cmd, data)| Property {
                    cmd: *cmd,
                    reserved: [0; 3],
                    data: *data,
                    pad: [0; 52],
                    result: 0,
                })
                .collect();
            let arg = Properties {
                num: list.len() as u32,
                props: list.as_ptr(),
            };
            let rc = unsafe { libc::ioctl(self.fe.as_raw_fd(), FE_SET_PROPERTY as _, &arg) };
            if rc < 0 {
                return Err(TunerError::Refused(
                    std::io::Error::last_os_error().to_string(),
                ));
            }
            Ok(())
        }

        fn status(&mut self) -> Result<Reading, TunerError> {
            let fd = self.fe.as_raw_fd();
            let mut st: u32 = 0;
            let mut strength: u16 = 0;
            let mut snr: u16 = 0;
            unsafe {
                if libc::ioctl(fd, FE_READ_STATUS as _, &mut st) < 0 {
                    return Err(TunerError::Unreachable("frontend status".into()));
                }
                libc::ioctl(fd, FE_READ_SIGNAL_STRENGTH as _, &mut strength);
                libc::ioctl(fd, FE_READ_SNR as _, &mut snr);
            }
            Ok(Reading {
                locked: st & FE_HAS_LOCK != 0,
                strength: (strength as u32 * 100 / 65535) as u8,
                quality: (snr as u32 * 100 / 65535) as u8,
            })
        }

        fn add_pid(&mut self, pid: u16) -> Result<(), TunerError> {
            let d = open_rw(&format!("/dev/dvb/adapter{}/demux0", self.adapter), false)?;
            let f = PesFilter {
                pid,
                input: 0,
                output: 2,
                pes_type: 20,
                flags: 4,
            };
            let fd = d.as_raw_fd();
            let rc = unsafe {
                libc::ioctl(fd, DMX_SET_BUFFER_SIZE as _, 1024 * 1024);
                libc::ioctl(fd, DMX_SET_PES_FILTER as _, &f)
            };
            if rc < 0 {
                return Err(TunerError::Refused(
                    std::io::Error::last_os_error().to_string(),
                ));
            }
            self.demux.push(d);
            Ok(())
        }

        fn clear_pids(&mut self) {
            self.demux.clear();
        }

        fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
            let mut buf = vec![0u8; 188 * 348];
            let mut p = libc::pollfd {
                fd: self.dvr.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let rc =
                unsafe { libc::poll(&mut p, 1, wait.as_millis().min(i32::MAX as u128) as i32) };
            if rc == 0 {
                return Err(TunerError::Timeout);
            }
            match self.dvr.read(&mut buf) {
                Ok(n) => {
                    buf.truncate(n / 188 * 188);
                    Ok(buf)
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Err(TunerError::Timeout),
                Err(e) => Err(TunerError::Unreachable(e.to_string())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        locked: bool,
        tuned: Vec<Vec<(u32, u32)>>,
        pids: Vec<u16>,
    }

    impl Frontend for Fake {
        fn caps(&self) -> Vec<System> {
            vec![System::DvbT2]
        }
        fn tune(&mut self, props: &[(u32, u32)], _: Option<LnbSetup>) -> Result<(), TunerError> {
            self.tuned.push(props.to_vec());
            Ok(())
        }
        fn status(&mut self) -> Result<Reading, TunerError> {
            Ok(Reading {
                locked: self.locked,
                strength: 80,
                quality: 90,
            })
        }
        fn add_pid(&mut self, pid: u16) -> Result<(), TunerError> {
            self.pids.push(pid);
            Ok(())
        }
        fn clear_pids(&mut self) {
            self.pids.clear();
        }
        fn read(&mut self, _: Duration) -> Result<Vec<u8>, TunerError> {
            Ok(vec![0x47; 188])
        }
    }

    #[test]
    fn terrestrial_properties_are_in_hz_and_end_with_tune() {
        let p = properties(&Tune::terrestrial(562_000, 8000, true));
        assert_eq!(p[0], (DTV_CLEAR, 0));
        assert!(p.contains(&(DTV_DELIVERY_SYSTEM, SYS_DVBT2)));
        assert!(p.contains(&(DTV_FREQUENCY, 562_000_000)));
        assert!(p.contains(&(DTV_BANDWIDTH_HZ, 8_000_000)));
        assert_eq!(*p.last().unwrap(), (DTV_TUNE, 0));
    }

    #[test]
    fn satellite_properties_use_the_lnb_intermediate_frequency() {
        let low = properties(&Tune::satellite(
            10_714_000,
            Polarisation::Horizontal,
            22_000,
            false,
        ));
        assert!(low.contains(&(DTV_FREQUENCY, 964_000)));
        assert!(low.contains(&(DTV_SYMBOL_RATE, 22_000_000)));
        let high = properties(&Tune::satellite(
            11_836_000,
            Polarisation::Vertical,
            27_500,
            true,
        ));
        assert!(high.contains(&(DTV_FREQUENCY, 1_236_000)));
        assert!(high.contains(&(DTV_DELIVERY_SYSTEM, SYS_DVBS2)));
    }

    #[test]
    fn lnb_voltage_and_tone_follow_polarisation_and_band() {
        let l = lnb_for(&Tune::satellite(
            11_836_000,
            Polarisation::Horizontal,
            27_500,
            false,
        ))
        .unwrap();
        assert!(l.voltage_18v && l.tone_22khz);
        let l = lnb_for(&Tune::satellite(
            10_714_000,
            Polarisation::Vertical,
            22_000,
            false,
        ))
        .unwrap();
        assert!(!l.voltage_18v && !l.tone_22khz);
        assert_eq!(lnb_for(&Tune::terrestrial(562_000, 8000, false)), None);
    }

    #[test]
    fn a_lock_opens_the_filters_and_no_lock_is_reported() {
        let d = LocalDvb::with_frontend(Box::new(Fake {
            locked: true,
            tuned: vec![],
            pids: vec![],
        }));
        let t = Tune::terrestrial(562_000, 8000, true);
        let mut s = d.open(&t, &[0, 17]).unwrap();
        assert_eq!(s.read(Duration::from_millis(10)).unwrap().len(), 188);
        assert_eq!(s.signal().unwrap().strength, 80);
        let d = LocalDvb::with_frontend(Box::new(Fake {
            locked: false,
            tuned: vec![],
            pids: vec![],
        }));
        assert_eq!(d.open(&t, &[0]).err(), Some(TunerError::NoLock));
    }

    #[test]
    fn a_second_open_while_the_frontend_is_held_is_busy() {
        let d = LocalDvb::with_frontend(Box::new(Fake {
            locked: true,
            tuned: vec![],
            pids: vec![],
        }));
        let _guard = d.frontend.lock().unwrap();
        assert_eq!(
            d.open(&Tune::terrestrial(562_000, 8000, true), &[0]).err(),
            Some(TunerError::Busy)
        );
    }
}
