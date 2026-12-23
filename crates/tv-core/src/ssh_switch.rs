use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use base64::Engine;
use sha2::{Digest, Sha256};

pub const DEFAULT_ON: bool = true;
pub const DIR_VAR: &str = "TVBENCH_SSH_DIR";
pub const BOOT_ENV_VAR: &str = "TVBENCH_BOOT_ENV";
const DEFAULT_BOOT_ENV: &str = "/boot/tvbench.env";
const BOOT_KEY: &str = "TVBENCH_SSH=";
const FLAG_FILE: &str = "enabled";
const HOST_KEY_FILE: &str = "dropbear_ed25519_host_key.pub";
const KEYS_FILE: &str = "authorized_keys.count";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    Default,
    Flag,
    BadFlag,
    Boot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SshState {
    pub on: bool,
    pub from: From,
}

impl SshState {
    pub fn word(&self) -> &'static str {
        if self.on { "On" } else { "Off" }
    }

    pub fn reason(&self) -> &'static str {
        match self.from {
            From::Default => "On by default",
            From::Flag => "Set in Settings",
            From::BadFlag => "The saved choice was unreadable, so the default applies",
            From::Boot => "Forced off by TVBENCH_SSH=off in tvbench.env on the SD card",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshFacts {
    pub fingerprint: Option<String>,
    pub keys: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct SshSwitch {
    dir: PathBuf,
    boot_env: PathBuf,
}

impl SshSwitch {
    pub fn new(dir: PathBuf, boot_env: PathBuf) -> SshSwitch {
        SshSwitch { dir, boot_env }
    }

    pub fn from_env() -> Option<SshSwitch> {
        let dir = std::env::var_os(DIR_VAR)?;
        let boot = std::env::var_os(BOOT_ENV_VAR).unwrap_or_else(|| DEFAULT_BOOT_ENV.into());
        Some(SshSwitch::new(dir.into(), boot.into()))
    }

    pub fn installed() -> SshSwitch {
        SshSwitch::from_env().unwrap_or_else(|| {
            let places = [
                ("/data/tvbench/ssh", DEFAULT_BOOT_ENV),
                ("/var/lib/tvbench/ssh", "/boot/firmware/tvbench.env"),
            ];
            let (dir, boot) = places
                .into_iter()
                .find(|(dir, _)| std::path::Path::new(dir).is_dir())
                .unwrap_or(places[0]);
            SshSwitch::new(dir.into(), boot.into())
        })
    }

    pub fn read(&self) -> SshState {
        if self.boot_forces_off() {
            return SshState {
                on: false,
                from: From::Boot,
            };
        }
        let flag = std::fs::read(self.dir.join(FLAG_FILE)).unwrap_or_default();
        let (on, from) = match String::from_utf8_lossy(&flag).trim() {
            "" => (DEFAULT_ON, From::Default),
            "on" => (true, From::Flag),
            "off" => (false, From::Flag),
            _ => (DEFAULT_ON, From::BadFlag),
        };
        SshState { on, from }
    }

    fn boot_forces_off(&self) -> bool {
        let text = std::fs::read(&self.boot_env).unwrap_or_default();
        String::from_utf8_lossy(&text)
            .lines()
            .filter_map(|l| l.trim().strip_prefix(BOOT_KEY))
            .next_back()
            .is_some_and(|v| v.trim_matches(['"', '\'']) == "off")
    }

    pub fn set(&self, on: bool) -> std::io::Result<()> {
        let word: &[u8] = if on { b"on\n" } else { b"off\n" };
        std::fs::create_dir_all(&self.dir)?;
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join(FLAG_FILE))?;
        f.write_all(word)?;
        f.set_len(word.len() as u64)?;
        f.sync_all()
    }

    pub fn facts(&self) -> SshFacts {
        let read = |name: &str| std::fs::read_to_string(self.dir.join(name)).ok();
        SshFacts {
            fingerprint: read(HOST_KEY_FILE).and_then(|t| fingerprint(&t)),
            keys: read(KEYS_FILE).and_then(|t| t.trim().parse().ok()),
        }
    }
}

pub fn fingerprint(public_key: &str) -> Option<String> {
    let mut parts = public_key.split_whitespace();
    let kind = parts.next()?;
    let blob = base64::engine::general_purpose::STANDARD
        .decode(parts.next()?)
        .ok()?;
    let name = blob.get(4..4 + kind.len())?;
    (name == kind.as_bytes()).then(|| {
        let hash = base64::engine::general_purpose::STANDARD_NO_PAD.encode(Sha256::digest(&blob));
        format!("SHA256:{hash}")
    })
}
