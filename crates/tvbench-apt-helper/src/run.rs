use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::apt::{self, Verb};
use crate::request::{MAX_REQUEST_BYTES, Request};
use crate::status::{State, Status};

pub const SECURITY_CONF: &str = "52tvbench-security-only";

#[derive(Clone, Debug)]
pub struct Config {
    pub request: PathBuf,
    pub status_dir: PathBuf,
    pub conf_dir: PathBuf,
    pub reboot_required: PathBuf,
    pub path: Option<std::ffi::OsString>,
}

impl Config {
    pub fn system() -> Config {
        let var = |k: &str, d: &str| PathBuf::from(std::env::var(k).unwrap_or_else(|_| d.into()));
        Config {
            request: var(
                "TVBENCH_APT_REQUEST",
                "/var/lib/tvbench/apt-request/request",
            ),
            status_dir: var("TVBENCH_APT_STATUS_DIR", "/var/lib/tvbench-updates"),
            conf_dir: var("TVBENCH_APT_CONF_DIR", "/etc/apt/apt.conf.d"),
            reboot_required: var("TVBENCH_APT_REBOOT_REQUIRED", "/var/run/reboot-required"),
            path: None,
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn security_conf(on: bool) -> String {
    let flag = if on { "1" } else { "0" };
    format!(
        "#clear Unattended-Upgrade::Origins-Pattern;\n\
#clear Unattended-Upgrade::Allowed-Origins;\n\
Unattended-Upgrade::Origins-Pattern {{ \"origin=Debian,codename=${{distro_codename}}-security,label=Debian-Security\"; }};\n\
Unattended-Upgrade::Automatic-Reboot \"false\";\n\
Unattended-Upgrade::Remove-Unused-Dependencies \"false\";\n\
APT::Periodic::Update-Package-Lists \"{flag}\";\n\
APT::Periodic::Unattended-Upgrade \"{flag}\";\n"
    )
}

pub fn security_enabled(conf_dir: &Path) -> bool {
    std::fs::read_to_string(conf_dir.join(SECURITY_CONF))
        .map(|t| t.contains("Unattended-Upgrade \"1\""))
        .unwrap_or(false)
}

pub fn read_request(path: &Path) -> Result<Request, String> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| format!("cannot read request: {e}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read request: {e}"))?;
    Request::parse(&bytes).map_err(|r| r.to_string())
}

pub fn handle(cfg: &Config) -> Status {
    let mut status = Status::read(&cfg.status_dir).unwrap_or_default();
    status.seq += 1;
    status.updated = now();
    status.exit_code = None;
    status.error.clear();
    status.security_auto = security_enabled(&cfg.conf_dir);
    let parsed = read_request(&cfg.request);
    let _ = std::fs::remove_file(&cfg.request);
    let request = match parsed {
        Ok(r) => r,
        Err(why) => {
            eprintln!("tvbench-apt-helper: refused request: {why}");
            status.state = State::Refused;
            status.action = "refused".into();
            status.error = format!("The request was refused: {why}");
            status.reboot_required = cfg.reboot_required.exists();
            let _ = status.write(&cfg.status_dir);
            return status;
        }
    };
    status.action = request.word().into();
    status.state = State::Running;
    let _ = status.write(&cfg.status_dir);
    match request {
        Request::Check => check(cfg, &mut status),
        Request::Upgrade => upgrade(cfg, &mut status),
        Request::Reboot => reboot(cfg, &mut status),
        Request::SecurityOn => security(cfg, &mut status, true),
        Request::SecurityOff => security(cfg, &mut status, false),
    }
    status.updated = now();
    status.reboot_required = cfg.reboot_required.exists();
    let _ = status.write(&cfg.status_dir);
    status
}

fn finish(status: &mut Status, out: &apt::Output) {
    status.exit_code = out.code;
    status.log = apt::last_lines(&out.text, 12);
    if out.code == Some(0) {
        status.state = State::Done;
    } else {
        status.state = State::Failed;
        status.error = apt::plain_error(out.code, &out.text);
    }
}

fn list_upgradable(cfg: &Config, status: &mut Status) -> apt::Output {
    let out = apt::apt_get(cfg.path.as_deref(), Verb::SimulateUpgrade);
    if out.code == Some(0) {
        status.upgradable = apt::parse_upgradable(&out.text);
    }
    out
}

fn check(cfg: &Config, status: &mut Status) {
    let update = apt::apt_get(cfg.path.as_deref(), Verb::Update);
    if update.code != Some(0) {
        finish(status, &update);
        return;
    }
    let listed = list_upgradable(cfg, status);
    if listed.code == Some(0) {
        status.last_check = Some(now());
    }
    finish(status, &listed);
}

fn upgrade(cfg: &Config, status: &mut Status) {
    let listed = list_upgradable(cfg, status);
    if listed.code != Some(0) {
        finish(status, &listed);
        return;
    }
    let names: Vec<String> = status.upgradable.iter().map(|p| p.name.clone()).collect();
    status.before = apt::installed_versions(cfg.path.as_deref(), &names);
    status.after.clear();
    let out = apt::apt_get(cfg.path.as_deref(), Verb::Upgrade);
    status.after = apt::installed_versions(cfg.path.as_deref(), &names);
    if out.code == Some(0) {
        status.upgradable.clear();
    }
    finish(status, &out);
}

fn reboot(cfg: &Config, status: &mut Status) {
    if !cfg.reboot_required.exists() {
        status.state = State::Refused;
        status.error = "No restart is needed".into();
        return;
    }
    let out = apt::reboot_now(cfg.path.as_deref());
    finish(status, &out);
}

fn security(cfg: &Config, status: &mut Status, on: bool) {
    let path = cfg.conf_dir.join(SECURITY_CONF);
    let tmp = cfg.conf_dir.join(format!("{SECURITY_CONF}.new"));
    let result = std::fs::write(&tmp, security_conf(on)).and_then(|_| std::fs::rename(&tmp, &path));
    match result {
        Ok(()) => {
            status.state = State::Done;
            status.exit_code = Some(0);
            status.security_auto = on;
        }
        Err(e) => {
            status.state = State::Failed;
            status.exit_code = Some(1);
            status.error = format!("Could not change the setting: {e}");
        }
    }
}
