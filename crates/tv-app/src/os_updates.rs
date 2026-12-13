use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tv_core::retry::{Backoff, Outcome};
use tvbench_apt_helper::request::Request;
use tvbench_apt_helper::status::{Package, State, Status};

pub const DEFAULT_REQUEST_DIR: &str = "/var/lib/tvbench/apt-request";
pub const DEFAULT_STATUS_DIR: &str = "/var/lib/tvbench-updates";
const POLL_EVERY: Duration = Duration::from_millis(1000);
const POLL_FAIL_CAP: Duration = Duration::from_secs(5);
const STALE_AFTER: Duration = Duration::from_secs(3 * 3600);

pub fn ago(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => {
            let m = secs / 60;
            format!("{m} minute{} ago", if m == 1 { "" } else { "s" })
        }
        3600..=86399 => {
            let h = secs / 3600;
            format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
        }
        _ => {
            let d = secs / 86400;
            format!("{d} day{} ago", if d == 1 { "" } else { "s" })
        }
    }
}

pub fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(3)).collect();
    format!("{cut}...")
}

pub fn package_list(packages: &[Package], limit: usize) -> String {
    let mut parts: Vec<String> = packages
        .iter()
        .take(limit)
        .map(|p| format!("{} {} to {}", p.name, p.from, p.to))
        .collect();
    if packages.len() > limit {
        parts.push(format!("and {} more", packages.len() - limit));
    }
    parts.join(", ")
}

pub struct OsUpdates {
    request: Option<PathBuf>,
    status_dir: PathBuf,
    pub status: Option<Status>,
    waiting_for: Option<(u64, Request)>,
    confirm: bool,
    poll_backoff: Backoff,
    clock: Duration,
    now: Box<dyn Fn() -> u64 + Send>,
}

fn wall_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl OsUpdates {
    pub fn absent() -> OsUpdates {
        OsUpdates {
            request: None,
            status_dir: PathBuf::from(DEFAULT_STATUS_DIR),
            status: None,
            waiting_for: None,
            confirm: false,
            poll_backoff: Backoff::with_cap(POLL_EVERY, POLL_FAIL_CAP),
            clock: Duration::ZERO,
            now: Box::new(wall_seconds),
        }
    }

    pub fn at(request_dir: &Path, status_dir: &Path) -> OsUpdates {
        let mut u = OsUpdates::absent();
        u.request = Some(request_dir.join("request"));
        u.status_dir = status_dir.to_path_buf();
        u.status = Status::read(status_dir);
        u
    }

    pub fn from_env() -> OsUpdates {
        let req = std::env::var("TVBENCH_APT_REQUEST_DIR").unwrap_or(DEFAULT_REQUEST_DIR.into());
        let status = std::env::var("TVBENCH_APT_STATUS_DIR").unwrap_or(DEFAULT_STATUS_DIR.into());
        if Path::new(&req).is_dir() {
            OsUpdates::at(Path::new(&req), Path::new(&status))
        } else {
            OsUpdates::absent()
        }
    }

    pub fn set_clock(&mut self, now: Box<dyn Fn() -> u64 + Send>) {
        self.now = now;
    }

    pub fn available(&self) -> bool {
        self.request.is_some()
    }

    pub fn busy(&self) -> bool {
        self.waiting_for.is_some()
            || self
                .status
                .as_ref()
                .is_some_and(|s| s.state == State::Running && !self.stale(s))
    }

    fn stale(&self, s: &Status) -> bool {
        (self.now)().saturating_sub(s.updated) > STALE_AFTER.as_secs()
    }

    pub fn reboot_required(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.reboot_required)
    }

    pub fn security_auto(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.security_auto)
    }

    pub fn upgradable(&self) -> &[Package] {
        self.status
            .as_ref()
            .map(|s| s.upgradable.as_slice())
            .unwrap_or(&[])
    }

    pub fn confirming(&self) -> bool {
        self.confirm
    }

    pub fn cancel_confirm(&mut self) {
        self.confirm = false;
    }

    pub fn send(&mut self, request: Request) -> Result<(), String> {
        let Some(path) = &self.request else {
            return Err("Updates are not available on this system".into());
        };
        if self.busy() {
            return Err("An update step is still running".into());
        }
        let tmp = path.with_extension("tmp");
        let write = std::fs::write(&tmp, request.line()).and_then(|_| std::fs::rename(&tmp, path));
        write.map_err(|e| format!("Could not send the request: {e}"))?;
        self.waiting_for = Some((self.status.as_ref().map(|s| s.seq).unwrap_or(0), request));
        self.confirm = false;
        Ok(())
    }

    pub fn check(&mut self) -> Result<(), String> {
        self.send(Request::Check)
    }

    pub fn press_install(&mut self) -> Result<InstallStep, String> {
        if self.busy() {
            return Err("An update step is still running".into());
        }
        if self.upgradable().is_empty() {
            return Ok(InstallStep::NothingToInstall);
        }
        if !self.confirm {
            self.confirm = true;
            return Ok(InstallStep::Confirm);
        }
        self.send(Request::Upgrade)?;
        Ok(InstallStep::Started)
    }

    pub fn restart(&mut self) -> Result<(), String> {
        if !self.reboot_required() {
            return Err("No restart is needed".into());
        }
        self.send(Request::Reboot)
    }

    pub fn toggle_security(&mut self) -> Result<bool, String> {
        let on = !self.security_auto();
        self.send(if on {
            Request::SecurityOn
        } else {
            Request::SecurityOff
        })?;
        Ok(on)
    }

    pub fn poll(&mut self, dt: Duration, frame: Duration) {
        self.clock += dt;
        if self.request.is_none() || !self.poll_backoff.is_ready(self.clock) {
            return;
        }
        let outcome = if self.refresh() { Outcome::Wait(POLL_EVERY) } else { Outcome::Failed };
        self.poll_backoff.rearm(outcome, self.clock, frame);
    }

    pub fn next_poll_in(&self) -> Duration {
        self.poll_backoff.remaining(self.clock)
    }

    pub fn refresh(&mut self) -> bool {
        let Some(read) = Status::read(&self.status_dir) else {
            return false;
        };
        if let Some((seq, _)) = self.waiting_for
            && read.seq > seq
            && read.state != State::Running
        {
            self.waiting_for = None;
        }
        self.status = Some(read);
        true
    }

    pub fn check_value(&self) -> String {
        if self.pending(Request::Check) {
            return "Checking".into();
        }
        if self.waiting_for.is_some() {
            return "Wait".into();
        }
        match self.status.as_ref().and_then(|s| s.last_check) {
            Some(_) => format!("{} to install", self.upgradable().len()),
            None => "Check now".into(),
        }
    }

    pub fn check_hint(&self) -> String {
        let when = match self.status.as_ref().and_then(|s| s.last_check) {
            Some(t) => format!("Last checked {}", ago((self.now)(), t)),
            None => "Never checked. Press OK to look for updates".into(),
        };
        format!("{when}. Contacts only the apt sources of this system")
    }

    pub fn install_value(&self) -> String {
        if self.pending(Request::Upgrade) {
            return "Installing".into();
        }
        if self.confirm {
            return "Press OK to confirm".into();
        }
        match self.upgradable().len() {
            0 => "Nothing to install".into(),
            n => format!("Install {n}"),
        }
    }

    pub fn install_hint(&self) -> String {
        if self.upgradable().is_empty() {
            return "Press Check for updates first".into();
        }
        let list = package_list(self.upgradable(), 6);
        if self.confirm {
            format!("Will install: {list}")
        } else {
            list
        }
    }

    pub fn restart_value(&self) -> String {
        if self.pending(Request::Reboot) {
            "Restarting".into()
        } else {
            "Restart now".into()
        }
    }

    pub fn restart_hint(&self) -> String {
        "An installed update needs a restart to finish".into()
    }

    pub fn security_value(&self) -> String {
        if self.security_auto() { "On" } else { "Off" }.into()
    }

    pub fn security_hint(&self) -> String {
        "Install only security updates by themselves, nothing else, never restarts".into()
    }

    pub fn result_value(&self) -> String {
        match &self.status {
            None => "No result yet".into(),
            Some(s) => match s.state {
                State::Idle => "No result yet".into(),
                State::Running => "Running".into(),
                State::Done => "Done".into(),
                State::Failed => match s.exit_code {
                    Some(c) => format!("Failed, code {c}"),
                    None => "Failed".into(),
                },
                State::Refused => "Refused".into(),
            },
        }
    }

    pub fn result_hint(&self) -> String {
        let Some(s) = &self.status else {
            return "Results of the last update step show here".into();
        };
        let code = s
            .exit_code
            .map(|c| format!(" Exit code {c}."))
            .unwrap_or_default();
        match s.state {
            State::Failed | State::Refused => short(s.error.trim_end_matches('.'), 64),
            State::Done if s.action == "upgrade" => {
                format!("Installed {} packages.{code}", s.before.len())
            }
            State::Done => format!("Last step {} finished.{code}", s.action),
            State::Running => format!("Step {} is running", s.action),
            State::Idle => "Results of the last update step show here".into(),
        }
    }

    fn pending(&self, request: Request) -> bool {
        self.waiting_for.is_some_and(|(_, r)| r == request)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallStep {
    NothingToInstall,
    Confirm,
    Started,
}
