use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const DEFAULT_DIR: &str = "/run/tvbench-cec";
const REFRESH: Duration = Duration::from_secs(1);

pub struct CecLink {
    dir: Option<PathBuf>,
    summary: String,
    read_at: Option<Instant>,
}

impl CecLink {
    pub fn new(dir: Option<PathBuf>) -> CecLink {
        CecLink {
            dir,
            summary: String::new(),
            read_at: None,
        }
    }

    pub fn from_env() -> CecLink {
        let dir = std::env::var_os("TVBENCH_CEC_DIR")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(DEFAULT_DIR)));
        CecLink::new(dir.filter(|d| d.exists()))
    }

    pub fn available(&self) -> bool {
        self.dir.is_some()
    }

    pub fn refresh(&mut self) {
        let Some(dir) = &self.dir else { return };
        if self.read_at.is_some_and(|t| t.elapsed() < REFRESH) {
            return;
        }
        self.read_at = Some(Instant::now());
        self.summary = fs::read_to_string(dir.join("summary")).unwrap_or_default();
    }

    pub fn summary(&self) -> String {
        if self.dir.is_none() {
            return "CEC service not running".to_string();
        }
        let lines: Vec<&str> = self.summary.lines().collect();
        if lines.is_empty() {
            return "Waiting for the CEC service".to_string();
        }
        lines.join("  |  ")
    }

    fn command(&self, name: &str) -> bool {
        match &self.dir {
            Some(dir) => fs::write(dir.join("cmd").join(name), b"").is_ok(),
            None => false,
        }
    }

    pub fn wake(&self) -> bool {
        self.command("wake")
    }

    pub fn make_active(&self) -> bool {
        self.command("active")
    }

    pub fn dump(&self) -> bool {
        self.command("dump")
    }
}
