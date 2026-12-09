use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use crate::netctl::{
    Event, MAX_REQUEST_BYTES, MAX_SECRET_BYTES, REPLY_FILE, REQUEST_FILE, Reply, Request,
    SECRET_FILE, valid_secret,
};
use crate::netengine::{Engine, Nmcli, Output, argv_list_connections};
use crate::netstatus::parse_saved_wifi;

pub const SAVED_FILE: &str = "net-saved";

pub struct SystemNmcli {
    program: OsString,
    secret_path: PathBuf,
}

impl SystemNmcli {
    pub fn new() -> SystemNmcli {
        SystemNmcli::at("nmcli")
    }

    pub fn at(program: impl Into<OsString>) -> SystemNmcli {
        SystemNmcli {
            program: program.into(),
            secret_path: PathBuf::from("/run/tvbench-net-psk"),
        }
    }

    pub fn with_secret_path(mut self, path: impl Into<PathBuf>) -> SystemNmcli {
        self.secret_path = path.into();
        self
    }
}

impl Default for SystemNmcli {
    fn default() -> Self {
        SystemNmcli::new()
    }
}

impl Nmcli for SystemNmcli {
    fn run_with_secret(&mut self, args: &[String], secret: &str) -> Output {
        let _ = std::fs::remove_file(&self.secret_path);
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&self.secret_path);
        let written = match made {
            Ok(mut f) => f.write_all(secret.as_bytes()).is_ok(),
            Err(_) => false,
        };
        if !written {
            let _ = std::fs::remove_file(&self.secret_path);
            return Output {
                ok: false,
                stdout: String::new(),
                stderr: "could not write the password file".into(),
            };
        }
        let mut full = args.to_vec();
        full.push("passwd-file".into());
        full.push(self.secret_path.to_string_lossy().to_string());
        let out = self.run(&full);
        let _ = std::fs::remove_file(&self.secret_path);
        out
    }

    fn run(&mut self, args: &[String]) -> Output {
        let out = Command::new(&self.program)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output();
        match out {
            Ok(o) => Output {
                ok: o.status.success(),
                stdout: String::from_utf8_lossy(&o.stdout).to_string(),
                stderr: String::from_utf8_lossy(&o.stderr).to_string(),
            },
            Err(e) => Output {
                ok: false,
                stdout: String::new(),
                stderr: e.to_string(),
            },
        }
    }
}

pub struct Owner {
    pub uid: u32,
    pub gid: u32,
}

pub fn passwd_entry(passwd: &str, user: &str) -> Option<Owner> {
    passwd.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() >= 4 && f[0] == user).then(|| Owner {
            uid: f[2].parse().unwrap_or(u32::MAX),
            gid: f[3].parse().unwrap_or(u32::MAX),
        })
    })
}

pub struct Helper<N: Nmcli> {
    dir: PathBuf,
    state: PathBuf,
    engine: Engine<N>,
    allowed_uids: Vec<u32>,
    reply_owner: Option<Owner>,
    boot: SystemTime,
    saved_written: bool,
}

pub struct HelperSetup {
    pub dir: PathBuf,
    pub state: PathBuf,
    pub allowed_uids: Vec<u32>,
    pub reply_owner: Option<Owner>,
    pub boot: SystemTime,
}

#[derive(Debug)]
enum Taken {
    Nothing,
    Refused(&'static str, Vec<u8>),
    Bytes(Vec<u8>),
}

impl<N: Nmcli> Helper<N> {
    pub fn new(setup: HelperSetup, nmcli: N) -> Helper<N> {
        Helper {
            dir: setup.dir,
            state: setup.state,
            engine: Engine::new(nmcli),
            allowed_uids: setup.allowed_uids,
            reply_owner: setup.reply_owner,
            boot: setup.boot,
            saved_written: false,
        }
    }

    pub fn engine(&self) -> &Engine<N> {
        &self.engine
    }

    pub fn start(&mut self) {
        if let Ok(text) = std::fs::read_to_string(&self.state) {
            let reply = self.engine.recover(&text);
            let _ = std::fs::remove_file(&self.state);
            match reply {
                Some(r) => {
                    eprintln!("tvbench-net: restored previous address settings after a restart");
                    self.write_reply(&r);
                }
                None => eprintln!("tvbench-net: ignored an unreadable pending state file"),
            }
        }
        self.write_saved();
    }

    pub fn step(&mut self, now: Duration) {
        if !self.saved_written && self.dir.is_dir() {
            self.write_saved();
        }
        if let Some(r) = self.engine.tick(now) {
            let _ = std::fs::remove_file(&self.state);
            self.write_reply(&r);
            self.write_saved();
        }
        let secret_path = self.dir.join(SECRET_FILE);
        match self.take(&self.dir.join(REQUEST_FILE), MAX_REQUEST_BYTES) {
            Taken::Nothing => {}
            Taken::Refused(why, bytes) => {
                eprintln!("tvbench-net: refused a request: {why}");
                let _ = std::fs::remove_file(&secret_path);
                if let Some(id) = leading_id(&bytes) {
                    self.write_reply(&Reply::new(id, Event::Failed, "The request was refused"));
                }
            }
            Taken::Bytes(bytes) => self.handle_bytes(now, &bytes),
        }
    }

    fn handle_bytes(&mut self, now: Duration, bytes: &[u8]) {
        let secret_path = self.dir.join(SECRET_FILE);
        let (id, req) = match crate::netctl::parse_request(bytes) {
            Ok(x) => x,
            Err(why) => {
                eprintln!("tvbench-net: refused a request: {why}");
                let _ = std::fs::remove_file(&secret_path);
                if let Some(id) = leading_id(bytes) {
                    self.write_reply(&Reply::new(id, Event::Failed, "The request was refused"));
                }
                return;
            }
        };
        let secret = self.read_secret(&secret_path, &req);
        let reply = match (&req, &secret) {
            (Request::WifiConnect { .. }, Err(why)) => {
                eprintln!("tvbench-net: refused the password: {why}");
                Reply::new(id, Event::Failed, "The password was refused")
            }
            _ => self.engine.handle(
                now,
                id,
                &req,
                secret.as_ref().ok().and_then(|s| s.as_deref()),
            ),
        };
        match self.engine.pending_text() {
            Some(t) => {
                let _ = std::fs::write(&self.state, t);
            }
            None => {
                let _ = std::fs::remove_file(&self.state);
            }
        }
        self.write_reply(&reply);
        self.write_saved();
    }

    fn read_secret(&self, path: &Path, req: &Request) -> Result<Option<String>, &'static str> {
        let taken = self.take(path, MAX_SECRET_BYTES + 1);
        if !req.takes_secret() {
            return Ok(None);
        }
        match taken {
            Taken::Nothing => Ok(None),
            Taken::Refused(why, _) => Err(why),
            Taken::Bytes(b) => {
                let text = std::str::from_utf8(&b).map_err(|_| "not utf-8")?;
                let text = text.strip_suffix('\n').unwrap_or(text);
                if text.is_empty() {
                    return Ok(None);
                }
                valid_secret(text)?;
                Ok(Some(text.to_string()))
            }
        }
    }

    fn take(&self, path: &Path, max: usize) -> Taken {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path);
        let mut file = match file {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Taken::Nothing,
            Err(_) => {
                let _ = std::fs::remove_file(path);
                return Taken::Refused("could not open it safely", Vec::new());
            }
        };
        let meta = match file.metadata() {
            Ok(m) => m,
            Err(_) => {
                let _ = std::fs::remove_file(path);
                return Taken::Refused("could not stat it", Vec::new());
            }
        };
        let mut bytes = Vec::new();
        let read = if meta.is_file() {
            Read::take(&mut file, max as u64 + 1).read_to_end(&mut bytes)
        } else {
            Ok(0)
        };
        let _ = std::fs::remove_file(path);
        if !meta.is_file() {
            return Taken::Refused("not a regular file", bytes);
        }
        if !self.allowed_uids.contains(&meta.uid()) {
            return Taken::Refused("owner not allowed", bytes);
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if modified < self.boot {
            return Taken::Refused("older than the boot", bytes);
        }
        if read.is_err() {
            return Taken::Refused("unreadable", bytes);
        }
        if bytes.len() > max {
            return Taken::Refused("too long", bytes);
        }
        Taken::Bytes(bytes)
    }

    fn write_private(&self, name: &str, text: &str) {
        let target = self.dir.join(name);
        let tmp = self.dir.join(format!("{name}.tmp"));
        let _ = std::fs::remove_file(&tmp);
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp);
        let Ok(mut f) = made else {
            eprintln!("tvbench-net: could not write {name}");
            return;
        };
        if f.write_all(text.as_bytes()).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return;
        }
        if let Some(o) = &self.reply_owner {
            let _ = std::os::unix::fs::fchown(&f, Some(o.uid), Some(o.gid));
        }
        drop(f);
        let _ = std::fs::rename(&tmp, &target);
    }

    fn write_reply(&self, reply: &Reply) {
        self.write_private(REPLY_FILE, &reply.to_text());
    }

    fn write_saved(&mut self) {
        let out = self.engine_saved();
        let text: String = out.iter().map(|n| format!("{n}\n")).collect();
        self.write_private(SAVED_FILE, &text);
        self.saved_written = self.dir.join(SAVED_FILE).exists();
    }

    fn engine_saved(&mut self) -> Vec<String> {
        let o = self.engine.nmcli_mut().run(&argv_list_connections());
        parse_saved_wifi(&o.stdout)
    }
}

fn leading_id(bytes: &[u8]) -> Option<u64> {
    let digits: Vec<u8> = bytes
        .iter()
        .copied()
        .take_while(|b| b.is_ascii_digit())
        .take(10)
        .collect();
    std::str::from_utf8(&digits).ok()?.parse().ok()
}

pub fn read_saved(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(SAVED_FILE))
        .map(|t| t.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    struct Rig {
        root: PathBuf,
        dir: PathBuf,
        log: PathBuf,
        nmcli: PathBuf,
    }

    fn rig(name: &str) -> Rig {
        let root =
            std::env::temp_dir().join(format!("tvb-nethelper-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("run");
        std::fs::create_dir_all(&dir).unwrap();
        let log = root.join("calls.log");
        let nmcli = root.join("nmcli");
        let script = format!(
            "#!/bin/bash\nprintf '%s\\n' \"$*\" >> '{}'\nfor a in \"$@\"; do printf '[%s]' \"$a\" >> '{}.argv'; done; echo >> '{}.argv'\nall=(\"$@\"); for ((i=0;i<${{#all[@]}};i++)); do if [ \"${{all[i]}}\" = passwd-file ]; then cat \"${{all[i+1]}}\" > '{}.psk'; stat -c %a \"${{all[i+1]}}\" > '{}.mode'; fi; done\ncase \"$*\" in\n  *'connection show'*'--active'*) echo 'Wired connection 1:802-3-ethernet:end0';;\n  *'connection show id'*) printf 'ipv4.method:auto\\nipv4.addresses:--\\nipv4.gateway:--\\nipv4.dns:--\\n';;\n  *'NAME,TYPE'*) printf 'Wired connection 1:802-3-ethernet\\nHollow Oak:802-11-wireless\\n';;\n  *'connection up id Cafe'*) echo 'Error: Secrets were required, but not provided.' >&2; exit 4;;\nesac\nexit 0\n",
            log.display(),
            log.display(),
            log.display(),
            log.display(),
            log.display()
        );
        std::fs::write(&nmcli, script).unwrap();
        std::fs::set_permissions(&nmcli, std::fs::Permissions::from_mode(0o755)).unwrap();
        Rig {
            root,
            dir,
            log,
            nmcli,
        }
    }

    impl Rig {
        fn helper(&self) -> Helper<SystemNmcli> {
            let uid = std::fs::metadata(&self.dir).unwrap().uid();
            Helper::new(
                HelperSetup {
                    dir: self.dir.clone(),
                    state: self.root.join("pending"),
                    allowed_uids: vec![uid],
                    reply_owner: None,
                    boot: SystemTime::UNIX_EPOCH,
                },
                SystemNmcli::at(&self.nmcli).with_secret_path(self.root.join("psk")),
            )
        }

        fn put(&self, name: &str, text: &[u8]) {
            std::fs::write(self.dir.join(name), text).unwrap();
        }

        fn mutating_calls(&self) -> Vec<String> {
            std::fs::read_to_string(&self.log)
                .unwrap_or_default()
                .lines()
                .filter(|l| !l.starts_with("-t "))
                .map(str::to_string)
                .collect()
        }

        fn reply(&self) -> Option<Reply> {
            Reply::parse(&std::fs::read_to_string(self.dir.join(REPLY_FILE)).ok()?)
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn at(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn a_request_file_runs_the_fixed_command_and_is_deleted() {
        let r = rig("rescan");
        let mut h = r.helper();
        h.start();
        r.put(REQUEST_FILE, b"11 wifi-rescan\n");
        h.step(at(0));
        assert!(!r.dir.join(REQUEST_FILE).exists());
        assert_eq!(r.mutating_calls(), ["device wifi rescan"]);
        let reply = r.reply().unwrap();
        assert_eq!((reply.id, reply.event), (11, Event::Done));
    }

    #[test]
    fn the_password_comes_from_its_own_file_and_is_deleted() {
        let r = rig("secret");
        let mut h = r.helper();
        h.start();
        r.put(SECRET_FILE, b"hunter2 x\n");
        r.put(REQUEST_FILE, b"3 wifi-connect Cafe: Guest; $(id)\n");
        h.step(at(0));
        assert!(!r.dir.join(SECRET_FILE).exists());
        assert!(!r.root.join("psk").exists());
        let argv = std::fs::read_to_string(format!("{}.argv", r.log.display())).unwrap();
        assert!(!argv.contains("hunter2"), "password on a command line: {argv}");
        assert!(argv.contains("[connection][add][type][wifi][con-name][Cafe: Guest; $(id)]"));
        assert!(argv.contains("[passwd-file]"));
        let seen = std::fs::read_to_string(format!("{}.psk", r.log.display())).unwrap();
        assert_eq!(seen, "wifi-sec.psk:hunter2 x\n");
        let mode = std::fs::read_to_string(format!("{}.mode", r.log.display())).unwrap();
        assert_eq!(mode.trim(), "600");
        let reply = r.reply().unwrap();
        assert_eq!(reply.event, Event::Failed);
        assert_eq!(reply.message, "The password was not accepted");
    }

    #[test]
    fn hostile_requests_run_nothing_and_are_deleted() {
        let r = rig("hostile");
        let mut h = r.helper();
        h.start();
        let long = format!("5 wifi-connect {}\n", "a".repeat(600));
        for text in [
            "5 wifi-connect -x\n".to_string(),
            "5 reboot\n".into(),
            "5 wifi-rescan; reboot\n".into(),
            "5 set-hostname $(id)\n".into(),
            "5 wifi-forget a\nb\n".into(),
            "5 set-ip static 10.0.0.5/24 10.9.9.1\n".into(),
            long,
            "garbage".into(),
        ] {
            r.put(SECRET_FILE, b"pw\n");
            r.put(REQUEST_FILE, text.as_bytes());
            h.step(at(0));
            assert!(!r.dir.join(REQUEST_FILE).exists(), "{text}");
            assert!(!r.dir.join(SECRET_FILE).exists(), "{text}");
        }
        assert!(r.mutating_calls().is_empty(), "{:?}", r.mutating_calls());
    }

    #[test]
    fn a_symlink_or_a_stranger_or_a_stale_file_is_never_followed() {
        let r = rig("links");
        let mut h = r.helper();
        h.start();
        let real = r.root.join("elsewhere");
        std::fs::write(&real, "9 wifi-rescan\n").unwrap();
        std::os::unix::fs::symlink(&real, r.dir.join(REQUEST_FILE)).unwrap();
        h.step(at(0));
        assert!(r.mutating_calls().is_empty());
        assert!(real.exists());
        assert!(!r.dir.join(REQUEST_FILE).exists());

        let mut stranger = r.helper();
        stranger.allowed_uids = vec![u32::MAX - 7];
        r.put(REQUEST_FILE, b"9 wifi-rescan\n");
        stranger.step(at(0));
        assert!(r.mutating_calls().is_empty());

        let mut stale = r.helper();
        stale.boot = SystemTime::now() + Duration::from_secs(3600);
        r.put(REQUEST_FILE, b"9 wifi-rescan\n");
        stale.step(at(0));
        assert!(r.mutating_calls().is_empty());

        std::fs::create_dir(r.dir.join(REQUEST_FILE)).unwrap();
        h.step(at(0));
        assert!(r.mutating_calls().is_empty());
    }

    #[test]
    fn an_unconfirmed_static_address_reverts_with_a_real_timer_in_the_helper() {
        let r = rig("revert");
        let mut h = r.helper();
        h.start();
        r.put(
            REQUEST_FILE,
            b"4 set-ip static 192.168.1.50/24 192.168.1.1 192.168.1.1\n",
        );
        h.step(at(100));
        let pending = r.reply().unwrap();
        assert_eq!((pending.event, pending.revert_secs), (Event::Pending, 20));
        assert!(r.root.join("pending").exists());
        h.step(at(119));
        assert_eq!(r.reply().unwrap().event, Event::Pending);
        h.step(at(120));
        let reverted = r.reply().unwrap();
        assert_eq!((reverted.id, reverted.event), (4, Event::Reverted));
        assert!(!r.root.join("pending").exists());
        let calls = r.mutating_calls();
        assert!(
            calls
                .iter()
                .any(|c| c.contains("ipv4.method manual ipv4.addresses 192.168.1.50/24"))
        );
        assert!(
            calls
                .last()
                .unwrap()
                .contains("connection up id Wired connection 1")
        );
        assert!(calls.iter().any(|c| c.contains("ipv4.method auto")));
    }

    #[test]
    fn a_confirm_through_the_file_keeps_the_change() {
        let r = rig("confirm");
        let mut h = r.helper();
        h.start();
        r.put(
            REQUEST_FILE,
            b"4 set-ip static 192.168.1.50/24 192.168.1.1\n",
        );
        h.step(at(0));
        r.put(REQUEST_FILE, b"5 confirm\n");
        h.step(at(5));
        assert_eq!(r.reply().unwrap().event, Event::Confirmed);
        let before = r.mutating_calls().len();
        h.step(at(60));
        assert_eq!(r.mutating_calls().len(), before);
        assert!(!r.root.join("pending").exists());
    }

    #[test]
    fn a_restart_during_the_window_restores_the_old_profile() {
        let r = rig("restart");
        let mut h = r.helper();
        h.start();
        r.put(
            REQUEST_FILE,
            b"4 set-ip static 192.168.1.50/24 192.168.1.1\n",
        );
        h.step(at(0));
        drop(h);
        let mut fresh = r.helper();
        fresh.start();
        assert_eq!(r.reply().unwrap().event, Event::Reverted);
        assert!(!r.root.join("pending").exists());
    }

    #[test]
    fn the_saved_wifi_names_are_published_for_the_launcher() {
        let r = rig("saved");
        let mut h = r.helper();
        h.start();
        assert_eq!(read_saved(&r.dir), ["Hollow Oak"]);
    }

    #[test]
    fn passwd_lookup_finds_the_tvbench_user() {
        let p = "root:x:0:0:root:/root:/bin/sh\ntvbench:x:995:994::/data/tvbench:/sbin/nologin\n";
        let o = passwd_entry(p, "tvbench").unwrap();
        assert_eq!((o.uid, o.gid), (995, 994));
        assert!(passwd_entry(p, "nobody").is_none());
    }
}
