#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::app_audio::PcmSink;
use crate::soft_audio::{OUT_CHANNELS, OUT_RATE};

pub const BUFFER_MS: u64 = 250;
const PULSE_SOCKET: &str = "/var/run/pulse/native";

enum Msg {
    Data(Vec<i16>),
    Flush,
}

trait Backend: Send {
    fn write(&mut self, pcm: &[i16]) -> Result<(), String>;
    fn latency_frames(&mut self) -> u64;
    fn flush(&mut self);
}

struct Shared {
    queued: AtomicU64,
    latency: AtomicU64,
    failed: AtomicBool,
}

pub struct ThreadedSink {
    name: String,
    tx: Option<SyncSender<Msg>>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

fn to_i16(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16)
        .collect()
}

impl ThreadedSink {
    fn spawn(name: String, mut backend: Box<dyn Backend>) -> ThreadedSink {
        let shared = Arc::new(Shared {
            queued: AtomicU64::new(0),
            latency: AtomicU64::new(0),
            failed: AtomicBool::new(false),
        });
        let (tx, rx): (SyncSender<Msg>, Receiver<Msg>) = sync_channel(64);
        let s = shared.clone();
        let worker = std::thread::Builder::new()
            .name("pcm-sink".into())
            .spawn(move || {
                loop {
                    let msg = match rx.recv_timeout(std::time::Duration::from_millis(10)) {
                        Ok(m) => m,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            s.latency.store(backend.latency_frames(), Ordering::Relaxed);
                            continue;
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    match msg {
                        Msg::Data(pcm) => {
                            let frames = (pcm.len() / OUT_CHANNELS) as u64;
                            let result = backend.write(&pcm);
                            s.latency.store(backend.latency_frames(), Ordering::Relaxed);
                            s.queued.fetch_sub(frames.min(s.queued.load(Ordering::Relaxed)), Ordering::Relaxed);
                            if let Err(e) = result {
                                log::warn!("pcm sink write failed: {e}");
                                s.failed.store(true, Ordering::Relaxed);
                            }
                        }
                        Msg::Flush => {
                            backend.flush();
                            s.latency.store(0, Ordering::Relaxed);
                        }
                    }
                }
            })
            .expect("pcm sink thread");
        ThreadedSink { name, tx: Some(tx), shared, worker: Some(worker) }
    }
}

impl PcmSink for ThreadedSink {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn space_frames(&self) -> usize {
        let cap = BUFFER_MS * OUT_RATE as u64 / 1000;
        let used = self.shared.queued.load(Ordering::Relaxed) + self.shared.latency.load(Ordering::Relaxed);
        cap.saturating_sub(used) as usize
    }

    fn write(&mut self, interleaved: &[f32]) {
        let frames = (interleaved.len() / OUT_CHANNELS) as u64;
        self.shared.queued.fetch_add(frames, Ordering::Relaxed);
        if let Some(tx) = &self.tx
            && tx.send(Msg::Data(to_i16(interleaved))).is_err()
        {
            self.shared.queued.fetch_sub(frames, Ordering::Relaxed);
        }
    }

    fn delay_frames(&self) -> u64 {
        self.shared.queued.load(Ordering::Relaxed) + self.shared.latency.load(Ordering::Relaxed)
    }

    fn flush(&mut self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Msg::Flush);
        }
        self.shared.queued.store(0, Ordering::Relaxed);
        self.shared.latency.store(0, Ordering::Relaxed);
    }
}

impl Drop for ThreadedSink {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

const PA_SAMPLE_S16LE: c_int = 3;
const PA_STREAM_PLAYBACK: c_int = 1;

type PaNew = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const SampleSpec,
    *const c_void,
    *const BufferAttr,
    *mut c_int,
) -> *mut c_void;
type PaWrite = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type PaLatency = unsafe extern "C" fn(*mut c_void, *mut c_int) -> u64;
type PaFlush = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
type PaFree = unsafe extern "C" fn(*mut c_void);

struct Pulse {
    _lib: libloading::Library,
    handle: *mut c_void,
    write: PaWrite,
    latency: PaLatency,
    flush: PaFlush,
    free: PaFree,
}

unsafe impl Send for Pulse {}

fn pulse_open(server: Option<&str>) -> Result<Pulse, String> {
    unsafe {
        let lib = ["libpulse-simple.so.0", "libpulse-simple.so"]
            .iter()
            .find_map(|n| libloading::Library::new(n).ok())
            .ok_or("libpulse-simple is not on this system")?;
        let new: PaNew = *lib.get::<PaNew>(b"pa_simple_new\0").map_err(|e| e.to_string())?;
        let write: PaWrite = *lib.get::<PaWrite>(b"pa_simple_write\0").map_err(|e| e.to_string())?;
        let latency: PaLatency =
            *lib.get::<PaLatency>(b"pa_simple_get_latency\0").map_err(|e| e.to_string())?;
        let flush: PaFlush = *lib.get::<PaFlush>(b"pa_simple_flush\0").map_err(|e| e.to_string())?;
        let free: PaFree = *lib.get::<PaFree>(b"pa_simple_free\0").map_err(|e| e.to_string())?;
        let spec = SampleSpec { format: PA_SAMPLE_S16LE, rate: OUT_RATE, channels: OUT_CHANNELS as u8 };
        let bytes_per_ms = OUT_RATE * OUT_CHANNELS as u32 * 2 / 1000;
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: bytes_per_ms * BUFFER_MS as u32,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: u32::MAX,
        };
        let app = CString::new("tvbench").unwrap();
        let stream = CString::new("playback").unwrap();
        let server_c = server.map(|s| CString::new(s).unwrap());
        let mut err: c_int = 0;
        let handle = new(
            server_c.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            app.as_ptr(),
            PA_STREAM_PLAYBACK,
            std::ptr::null(),
            stream.as_ptr(),
            &spec,
            std::ptr::null(),
            &attr,
            &mut err,
        );
        if handle.is_null() {
            return Err(format!("pa_simple_new failed with error {err}"));
        }
        Ok(Pulse { _lib: lib, handle, write, latency, flush, free })
    }
}

impl Backend for Pulse {
    fn write(&mut self, pcm: &[i16]) -> Result<(), String> {
        let mut err = 0;
        let rc = unsafe { (self.write)(self.handle, pcm.as_ptr().cast(), pcm.len() * 2, &mut err) };
        if rc < 0 { Err(format!("pa_simple_write error {err}")) } else { Ok(()) }
    }

    fn latency_frames(&mut self) -> u64 {
        let mut err = 0;
        let us = unsafe { (self.latency)(self.handle, &mut err) };
        if us == u64::MAX { 0 } else { us * OUT_RATE as u64 / 1_000_000 }
    }

    fn flush(&mut self) {
        let mut err = 0;
        unsafe { (self.flush)(self.handle, &mut err) };
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        unsafe { (self.free)(self.handle) };
    }
}

type SndOpen = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
type SndSetParams =
    unsafe extern "C" fn(*mut c_void, c_int, c_int, u32, u32, c_int, u32) -> c_int;
type SndWritei = unsafe extern "C" fn(*mut c_void, *const c_void, std::ffi::c_ulong) -> std::ffi::c_long;
type SndDelay = unsafe extern "C" fn(*mut c_void, *mut std::ffi::c_long) -> c_int;
type SndDrop = unsafe extern "C" fn(*mut c_void) -> c_int;
type SndRecover = unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int;
type SndClose = unsafe extern "C" fn(*mut c_void) -> c_int;

struct Alsa {
    _lib: libloading::Library,
    pcm: *mut c_void,
    writei: SndWritei,
    delay: SndDelay,
    drop_pcm: SndDrop,
    prepare: SndDrop,
    recover: SndRecover,
    close: SndClose,
}

unsafe impl Send for Alsa {}

const SND_PCM_STREAM_PLAYBACK: c_int = 0;
const SND_PCM_FORMAT_S16_LE: c_int = 2;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;

fn alsa_open(device: &str) -> Result<Alsa, String> {
    unsafe {
        let lib = ["libasound.so.2", "libasound.so"]
            .iter()
            .find_map(|n| libloading::Library::new(n).ok())
            .ok_or("libasound is not on this system")?;
        let open: SndOpen = *lib.get::<SndOpen>(b"snd_pcm_open\0").map_err(|e| e.to_string())?;
        let set: SndSetParams =
            *lib.get::<SndSetParams>(b"snd_pcm_set_params\0").map_err(|e| e.to_string())?;
        let writei: SndWritei = *lib.get::<SndWritei>(b"snd_pcm_writei\0").map_err(|e| e.to_string())?;
        let delay: SndDelay = *lib.get::<SndDelay>(b"snd_pcm_delay\0").map_err(|e| e.to_string())?;
        let drop_pcm: SndDrop = *lib.get::<SndDrop>(b"snd_pcm_drop\0").map_err(|e| e.to_string())?;
        let prepare: SndDrop = *lib.get::<SndDrop>(b"snd_pcm_prepare\0").map_err(|e| e.to_string())?;
        let recover: SndRecover =
            *lib.get::<SndRecover>(b"snd_pcm_recover\0").map_err(|e| e.to_string())?;
        let close: SndClose = *lib.get::<SndClose>(b"snd_pcm_close\0").map_err(|e| e.to_string())?;
        let name = CString::new(device).map_err(|e| e.to_string())?;
        let mut pcm: *mut c_void = std::ptr::null_mut();
        let rc = open(&mut pcm, name.as_ptr(), SND_PCM_STREAM_PLAYBACK, 0);
        if rc < 0 || pcm.is_null() {
            return Err(format!("snd_pcm_open {device} failed with {rc}"));
        }
        let rc = set(
            pcm,
            SND_PCM_FORMAT_S16_LE,
            SND_PCM_ACCESS_RW_INTERLEAVED,
            OUT_CHANNELS as u32,
            OUT_RATE,
            1,
            (BUFFER_MS * 1000) as u32,
        );
        if rc < 0 {
            close(pcm);
            return Err(format!("snd_pcm_set_params {device} failed with {rc}"));
        }
        Ok(Alsa { _lib: lib, pcm, writei, delay, drop_pcm, prepare, recover, close })
    }
}

impl Backend for Alsa {
    fn write(&mut self, pcm: &[i16]) -> Result<(), String> {
        let mut at = 0usize;
        let frames = pcm.len() / OUT_CHANNELS;
        let mut retries = 0;
        while at < frames {
            let n = unsafe {
                (self.writei)(
                    self.pcm,
                    pcm[at * OUT_CHANNELS..].as_ptr().cast(),
                    (frames - at) as std::ffi::c_ulong,
                )
            };
            if n < 0 {
                retries += 1;
                let rc = unsafe { (self.recover)(self.pcm, n as c_int, 1) };
                if rc < 0 || retries > 3 {
                    return Err(format!("snd_pcm_writei error {n}"));
                }
                continue;
            }
            at += n as usize;
        }
        Ok(())
    }

    fn latency_frames(&mut self) -> u64 {
        let mut d: std::ffi::c_long = 0;
        let rc = unsafe { (self.delay)(self.pcm, &mut d) };
        if rc < 0 { 0 } else { d.max(0) as u64 }
    }

    fn flush(&mut self) {
        unsafe {
            (self.drop_pcm)(self.pcm);
            (self.prepare)(self.pcm);
        }
    }
}

impl Drop for Alsa {
    fn drop(&mut self) {
        unsafe { (self.close)(self.pcm) };
    }
}

pub fn pulse_reachable() -> bool {
    std::os::unix::net::UnixStream::connect(PULSE_SOCKET).is_ok()
}

pub fn open_tv_sink() -> Result<Box<dyn PcmSink>, String> {
    let mut why = Vec::new();
    if pulse_reachable() {
        match pulse_open(None) {
            Ok(p) => return Ok(Box::new(ThreadedSink::spawn("PulseAudio".into(), Box::new(p)))),
            Err(e) => why.push(format!("PulseAudio: {e}")),
        }
    } else {
        why.push(format!("PulseAudio: {PULSE_SOCKET} is not reachable"));
    }
    for device in ["default", "plughw:0,0"] {
        match alsa_open(device) {
            Ok(a) => {
                return Ok(Box::new(ThreadedSink::spawn(format!("ALSA {device}"), Box::new(a))));
            }
            Err(e) => why.push(format!("ALSA {device}: {e}")),
        }
    }
    Err(why.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Recorder {
        got: Arc<Mutex<Vec<i16>>>,
    }

    impl Backend for Recorder {
        fn write(&mut self, pcm: &[i16]) -> Result<(), String> {
            self.got.lock().unwrap().extend_from_slice(pcm);
            Ok(())
        }
        fn latency_frames(&mut self) -> u64 {
            0
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn threaded_sink_converts_to_16_bit_and_reports_space() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let mut sink = ThreadedSink::spawn("test".into(), Box::new(Recorder { got: got.clone() }));
        let cap = (BUFFER_MS * OUT_RATE as u64 / 1000) as usize;
        assert_eq!(sink.space_frames(), cap);
        sink.write(&[1.0, -1.0, 0.0, 2.0]);
        drop(sink);
        assert_eq!(*got.lock().unwrap(), vec![32767, -32767, 0, 32767]);
    }

    #[test]
    fn a_full_sink_reports_less_delay_as_the_device_plays_without_new_writes() {
        struct Draining {
            buffered: u64,
            since: std::time::Instant,
        }
        impl Backend for Draining {
            fn write(&mut self, pcm: &[i16]) -> Result<(), String> {
                self.buffered = self.latency_frames() + (pcm.len() / OUT_CHANNELS) as u64;
                self.since = std::time::Instant::now();
                Ok(())
            }
            fn latency_frames(&mut self) -> u64 {
                let played = self.since.elapsed().as_micros() as u64 * OUT_RATE as u64 / 1_000_000;
                self.buffered.saturating_sub(played)
            }
            fn flush(&mut self) {}
        }
        let cap = (BUFFER_MS * OUT_RATE as u64 / 1000) as usize;
        let mut sink = ThreadedSink::spawn(
            "test".into(),
            Box::new(Draining { buffered: 0, since: std::time::Instant::now() }),
        );
        sink.write(&vec![0.0; 2 * cap]);
        let full = std::time::Instant::now();
        while sink.space_frames() == cap && full.elapsed().as_millis() < 500 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let start = sink.delay_frames();
        std::thread::sleep(std::time::Duration::from_millis(120));
        assert!(sink.delay_frames() + 2400 < start, "delay stuck at {} from {start}", sink.delay_frames());
        assert!(sink.space_frames() > 2400, "space {}", sink.space_frames());
    }

    #[test]
    fn queued_frames_drain_as_the_worker_writes() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let mut sink = ThreadedSink::spawn("test".into(), Box::new(Recorder { got }));
        sink.write(&vec![0.0; 2 * 480]);
        for _ in 0..5000 {
            if sink.delay_frames() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(sink.delay_frames(), 0);
    }
}
