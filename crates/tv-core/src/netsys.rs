use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::netctl::{REPLY_FILE, REQUEST_FILE, Reply, Request, SECRET_FILE};
use crate::nethelper::read_saved;
use crate::netstatus::{
    IfaceInfo, Kind, NMCLI_SCAN_LIMIT, NetBackend, NetSnapshot, PROBE_PORT, PROBE_TIMEOUT, Tcp,
    WifiAp, apply_device_show, parse_devices, parse_proc_wireless, parse_speed, parse_wifi_list,
};

const REPLY_POLL: Duration = Duration::from_millis(100);

pub struct SystemBackend {
    nmcli: PathBuf,
    sys: PathBuf,
    proc: PathBuf,
    dir: PathBuf,
    next_id: AtomicU64,
    turn: Mutex<()>,
}

impl SystemBackend {
    pub fn system() -> SystemBackend {
        let dir = std::env::var("TVBENCH_NET_DIR").unwrap_or_else(|_| "/run/tvbench".into());
        SystemBackend::at("nmcli", "/sys", "/proc", dir)
    }

    pub fn at(
        nmcli: impl Into<PathBuf>,
        sys: impl Into<PathBuf>,
        proc: impl Into<PathBuf>,
        dir: impl Into<PathBuf>,
    ) -> SystemBackend {
        let start = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64 % 1_000_000_000)
            .unwrap_or(1);
        SystemBackend {
            nmcli: nmcli.into(),
            sys: sys.into(),
            proc: proc.into(),
            dir: dir.into(),
            next_id: AtomicU64::new(start.max(1)),
            turn: Mutex::new(()),
        }
    }

    pub fn devices(&self) -> Result<Vec<IfaceInfo>, String> {
        self.read_nmcli(&["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"])
            .map(|out| parse_devices(&out))
    }

    pub fn request(
        &self,
        req: &Request,
        secret: Option<&str>,
        limit: Duration,
    ) -> Result<Reply, String> {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let sent = Instant::now();
        let id = self.send(req, secret)?;
        loop {
            if let Some(reply) = self.poll().into_iter().find(|r| r.id == id) {
                return Ok(reply);
            }
            if sent.elapsed() >= limit {
                self.withdraw();
                return Err("The network service did not answer".into());
            }
            std::thread::sleep(REPLY_POLL);
        }
    }

    pub fn fresh_scan(&self, settle: Duration) -> Result<Vec<WifiAp>, String> {
        match self.request(&Request::WifiRescan, None, NMCLI_SCAN_LIMIT) {
            Ok(r) if r.is_error() => {
                log::warn!("wifi rescan failed: {}", r.message);
                return self.scan();
            }
            Ok(_) => {}
            Err(why) => {
                log::warn!("wifi rescan got no answer: {why}");
                return self.scan();
            }
        }
        let started = Instant::now();
        std::thread::sleep(settle);
        loop {
            let found = self.scan()?;
            if !found.is_empty() || started.elapsed() >= NMCLI_SCAN_LIMIT {
                return Ok(found);
            }
            std::thread::sleep(REPLY_POLL);
        }
    }

    fn withdraw(&self) {
        for name in [REQUEST_FILE, SECRET_FILE] {
            let _ = std::fs::remove_file(self.dir.join(name));
        }
    }

    fn read_nmcli(&self, args: &[&str]) -> Result<String, String> {
        let out = Command::new(&self.nmcli)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .map_err(|_| "NetworkManager is not available".to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).to_string())
        } else {
            Err("NetworkManager did not answer".into())
        }
    }

    fn write_file(&self, name: &str, text: &str) -> Result<(), String> {
        let tmp = self.dir.join(format!("{name}.tmp"));
        let _ = std::fs::remove_file(&tmp);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|_| "The network service is not available".to_string())?;
        f.write_all(text.as_bytes())
            .map_err(|_| "The network service is not available".to_string())?;
        drop(f);
        std::fs::rename(&tmp, self.dir.join(name))
            .map_err(|_| "The network service is not available".to_string())
    }

    fn fill_link(&self, i: &mut IfaceInfo) {
        let base = self.sys.join("class/net").join(&i.name);
        i.link = std::fs::read_to_string(base.join("carrier"))
            .map(|c| c.trim() == "1")
            .unwrap_or(false);
        if i.kind == Kind::Ethernet {
            i.speed_mbps = std::fs::read_to_string(base.join("speed"))
                .ok()
                .and_then(|t| parse_speed(&t));
        } else if let Ok(w) = std::fs::read_to_string(self.proc.join("net/wireless")) {
            i.signal_dbm = parse_proc_wireless(&w, &i.name);
        }
    }
}

impl NetBackend for SystemBackend {
    fn snapshot(&self) -> Result<NetSnapshot, String> {
        let mut ifaces = self.devices()?;
        let wifi_list = self
            .read_nmcli(&[
                "-t",
                "-f",
                "IN-USE,SSID,SIGNAL,SECURITY",
                "device",
                "wifi",
                "list",
                "--rescan",
                "no",
            ])
            .unwrap_or_default();
        let saved = read_saved(&self.dir);
        let aps = parse_wifi_list(&wifi_list, &saved);
        for i in &mut ifaces {
            if !crate::netengine::device_name_ok(&i.name) {
                continue;
            }
            self.fill_link(i);
            if let Ok(show) = self.read_nmcli(&["-t", "device", "show", &i.name]) {
                apply_device_show(i, &show);
            }
            if i.kind == Kind::Wifi && i.connected {
                if let Some(a) = aps.iter().find(|a| a.in_use) {
                    i.ssid = Some(a.ssid.clone());
                    i.signal_pct = Some(a.signal);
                } else {
                    i.ssid = i.profile.clone();
                }
            }
        }
        let hostname = std::fs::read_to_string(self.proc.join("sys/kernel/hostname"))
            .map(|h| h.trim().to_string())
            .unwrap_or_default();
        Ok(NetSnapshot {
            ifaces,
            hostname,
            saved,
        })
    }

    fn scan(&self) -> Result<Vec<WifiAp>, String> {
        let out = self.read_nmcli(&[
            "-t",
            "-f",
            "IN-USE,SSID,SIGNAL,SECURITY",
            "device",
            "wifi",
            "list",
            "--rescan",
            "no",
        ])?;
        Ok(parse_wifi_list(&out, &read_saved(&self.dir)))
    }

    fn send(&self, req: &Request, secret: Option<&str>) -> Result<u64, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let _ = std::fs::remove_file(self.dir.join(REPLY_FILE));
        match secret {
            Some(s) if req.takes_secret() => self.write_file(SECRET_FILE, &format!("{s}\n"))?,
            _ => {
                let _ = std::fs::remove_file(self.dir.join(SECRET_FILE));
            }
        }
        self.write_file(REQUEST_FILE, &req.line(id))?;
        Ok(id)
    }

    fn poll(&self) -> Vec<Reply> {
        let path = self.dir.join(REPLY_FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Vec::new();
        };
        let _ = std::fs::remove_file(&path);
        Reply::parse(&text).into_iter().collect()
    }

    fn tcp(&self, addr: Ipv4Addr) -> Tcp {
        let target = SocketAddr::from((addr, PROBE_PORT));
        match TcpStream::connect_timeout(&target, PROBE_TIMEOUT) {
            Ok(_) => Tcp::Open,
            Err(e) => match e.kind() {
                std::io::ErrorKind::ConnectionRefused => Tcp::Refused,
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => Tcp::TimedOut,
                _ => Tcp::Unreachable,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::netctl::Event;

    fn tree(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("tvb-netsys-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for d in [
            "sys/class/net/end0",
            "sys/class/net/wlan0",
            "proc/net",
            "proc/sys/kernel",
            "run",
        ] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("sys/class/net/end0/carrier"), "1\n").unwrap();
        std::fs::write(root.join("sys/class/net/end0/speed"), "1000\n").unwrap();
        std::fs::write(root.join("sys/class/net/wlan0/carrier"), "1\n").unwrap();
        std::fs::write(root.join("proc/sys/kernel/hostname"), "tvbench\n").unwrap();
        std::fs::write(
            root.join("proc/net/wireless"),
            "Inter-| sta-|   Quality\n face | tus | link level noise\n wlan0: 0000   58.  -52.  -256 0 0 0 0 0 0\n",
        )
        .unwrap();
        std::fs::write(root.join("run/net-saved"), "Hollow Oak 5G\n").unwrap();
        let script = r#"#!/bin/bash
case "$*" in
  *"DEVICE,TYPE,STATE,CONNECTION device"*) printf 'end0:ethernet:connected:Wired connection 1\nwlan0:wifi:connected:Hollow Oak 5G\nlo:loopback:unmanaged:\n';;
  *"device show end0"*) printf 'GENERAL.HWADDR:2C\\:CF\\:67\\:AA\\:BB\\:CC\nIP4.ADDRESS[1]:192.168.1.20/24\nIP4.GATEWAY:192.168.1.1\nIP4.DNS[1]:192.168.1.1\n';;
  *"device show wlan0"*) printf 'GENERAL.HWADDR:2C\\:CF\\:67\\:11\\:22\\:33\nIP4.ADDRESS[1]:192.168.1.31/24\nIP4.GATEWAY:192.168.1.1\nIP4.DNS[1]:192.168.1.1\n';;
  *"wifi list"*) printf '*:Hollow Oak 5G:82:WPA2\n :Cafe\\: Guest:58:\n';;
  *) echo "unexpected: $*" >&2; exit 9;;
esac
"#;
        let p = root.join("nmcli");
        std::fs::write(&p, script).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        root
    }

    fn backend(root: &std::path::Path) -> SystemBackend {
        SystemBackend::at(
            root.join("nmcli"),
            root.join("sys"),
            root.join("proc"),
            root.join("run"),
        )
    }

    #[test]
    fn a_snapshot_reads_nmcli_terse_output_and_the_fake_sys_tree() {
        let root = tree("snap");
        let snap = backend(&root).snapshot().unwrap();
        assert_eq!(snap.hostname, "tvbench");
        assert_eq!(snap.ifaces.len(), 2);
        let eth = &snap.ifaces[0];
        assert_eq!(eth.link_text(), "Connected, 1000 Mb/s");
        assert_eq!(eth.mac, "2C:CF:67:AA:BB:CC");
        let wifi = &snap.ifaces[1];
        assert_eq!(wifi.link_text(), "Hollow Oak 5G, -52 dBm, 82%");
        assert_eq!(snap.active().unwrap().name, "end0");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_scan_marks_saved_and_secured_networks() {
        let root = tree("scan");
        let list = backend(&root).scan().unwrap();
        assert_eq!(list[0].ssid, "Hollow Oak 5G");
        assert!(list[0].saved && list[0].secured && list[0].in_use);
        assert_eq!(list[1].ssid, "Cafe: Guest");
        assert!(!list[1].secured);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_request_is_written_whole_with_a_private_secret_file() {
        let root = tree("send");
        let b = backend(&root);
        let id = b
            .send(
                &Request::WifiConnect {
                    ssid: "Cafe: Guest".into(),
                    hidden: false,
                },
                Some("pw d"),
            )
            .unwrap();
        let req = std::fs::read_to_string(root.join("run/net-request")).unwrap();
        assert_eq!(req, format!("{id} wifi-connect Cafe: Guest\n"));
        let meta = std::fs::metadata(root.join("run/net-secret")).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(
            std::fs::read_to_string(root.join("run/net-secret")).unwrap(),
            "pw d\n"
        );
        b.send(&Request::WifiRescan, Some("ignored")).unwrap();
        assert!(!root.join("run/net-secret").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn replies_are_read_once() {
        let root = tree("reply");
        let b = backend(&root);
        std::fs::write(
            root.join("run/net-reply"),
            Reply::new(4, Event::Reverted, "Went back").to_text(),
        )
        .unwrap();
        let got = b.poll();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].event, Event::Reverted);
        assert!(b.poll().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    fn scan_through_the_helper(name: &str, radio: &str) -> (Vec<String>, String) {
        use crate::nethelper::{Helper, HelperSetup, SystemNmcli};
        use std::os::unix::fs::MetadataExt;
        use std::sync::atomic::AtomicBool;

        let root = tree(name);
        let nmcli = root.join("root-nmcli");
        let log = root.join("calls");
        std::fs::write(
            &nmcli,
            format!(
                "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in 'device wifi rescan') {radio};; esac\n",
                log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&nmcli, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut helper = Helper::new(
            HelperSetup {
                dir: root.join("run"),
                state: root.join("pending"),
                allowed_uids: vec![std::fs::metadata(&root).unwrap().uid()],
                reply_owner: None,
                boot: std::time::SystemTime::UNIX_EPOCH,
            },
            SystemNmcli::at(&nmcli),
        );
        let done = AtomicBool::new(false);
        let found = std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(Ordering::SeqCst) {
                    helper.step(Duration::ZERO);
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            let found = backend(&root).fresh_scan(Duration::ZERO);
            done.store(true, Ordering::SeqCst);
            found.unwrap()
        });
        let calls = std::fs::read_to_string(&log).unwrap();
        let _ = std::fs::remove_dir_all(root);
        (found.into_iter().map(|a| a.ssid).collect(), calls)
    }

    #[test]
    fn a_fresh_scan_has_the_helper_turn_the_radio_on_and_reads_the_list_itself() {
        for (name, radio) in [
            ("scan-ok", "exit 0"),
            (
                "scan-soon",
                "echo 'Error: Scanning not allowed while unavailable.' >&2; exit 1",
            ),
            (
                "scan-none",
                "echo 'Error: No Wi-Fi device found.' >&2; exit 1",
            ),
        ] {
            let (found, calls) = scan_through_the_helper(name, radio);
            assert_eq!(found, ["Hollow Oak 5G", "Cafe: Guest"], "{name}");
            assert!(
                calls.contains("radio wifi on\ndevice wifi rescan\n"),
                "{name}: {calls}"
            );
            assert!(!calls.contains("wifi list"), "{name}: {calls}");
        }
    }

    #[test]
    fn a_request_nobody_answers_is_withdrawn_with_its_password() {
        let root = tree("withdraw");
        let b = backend(&root);
        let join = Request::WifiConnect {
            ssid: "Hollow Oak".into(),
            hidden: false,
        };
        let got = b.request(&join, Some("hunter2 x"), Duration::ZERO);
        assert_eq!(got.unwrap_err(), "The network service did not answer");
        assert!(!root.join("run/net-request").exists());
        assert!(!root.join("run/net-secret").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_missing_service_directory_is_a_plain_error() {
        let b = SystemBackend::at("nmcli", "/nonexistent", "/nonexistent", "/nonexistent/run");
        assert!(b.send(&Request::WifiRescan, None).is_err());
    }
}
