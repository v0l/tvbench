use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use tv_update::version::is_newer;

use crate::jobs::Job;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Failed(String),
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
}

#[derive(Deserialize, Default)]
struct ConfigFile {
    url: Option<String>,
}

pub fn url_from_config(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("update.toml")).ok()?;
    let file: ConfigFile = toml::from_str(&text).ok()?;
    file.url
        .map(|u| u.trim().to_string())
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
}

pub fn evaluate(current: &str, body: &[u8]) -> Status {
    let manifest: Manifest = match serde_json::from_slice(body) {
        Ok(m) => m,
        Err(_) => return Status::Failed("Not an update file".into()),
    };
    if tv_update::version::Version::parse(&manifest.version).is_none() {
        return Status::Failed("Bad version in update file".into());
    }
    if is_newer(current, &manifest.version) {
        Status::Available(manifest.version)
    } else {
        Status::UpToDate
    }
}

pub fn check(url: &str, current: &str, fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Status {
    match fetch(url) {
        Ok(body) => evaluate(current, &body),
        Err(e) => Status::Failed(short(&e)),
    }
}

fn short(error: &str) -> String {
    let line = error.lines().next().unwrap_or("").trim();
    if line.chars().count() > 60 {
        let cut: String = line.chars().take(57).collect();
        format!("{cut}...")
    } else if line.is_empty() {
        "Request failed".into()
    } else {
        line.to_string()
    }
}

pub struct UpdateCheck {
    url: Option<String>,
    current: String,
    pub status: Status,
    job: Option<Job<Status>>,
}

impl UpdateCheck {
    pub fn new(url: Option<String>) -> UpdateCheck {
        let status = if url.is_some() {
            Status::Idle
        } else {
            Status::Off
        };
        UpdateCheck {
            url,
            current: CURRENT_VERSION.to_string(),
            status,
            job: None,
        }
    }

    pub fn from_dir(dir: &Path) -> UpdateCheck {
        UpdateCheck::new(url_from_config(dir))
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    pub fn start(&mut self) -> bool {
        let Some(url) = self.url.clone() else {
            return false;
        };
        if self.job.is_some() {
            return false;
        }
        let current = self.current.clone();
        self.status = Status::Checking;
        self.job = Some(Job::spawn(Duration::from_secs(25), move |_| {
            check(&url, &current, &crate::textures::http_get)
        }));
        true
    }

    pub fn poll(&mut self) {
        let Some(job) = &mut self.job else {
            return;
        };
        match job.poll() {
            Some(status) => {
                self.status = status;
                self.job = None;
            }
            None if !job.is_pending() => {
                self.status = Status::Failed("Check was cancelled".into());
                self.job = None;
            }
            None => {}
        }
    }

    pub fn value_label(&self) -> String {
        match &self.status {
            Status::Off => "Off".into(),
            Status::Idle => "Check now".into(),
            Status::Checking => "Checking".into(),
            Status::UpToDate => "Up to date".into(),
            Status::Available(_) => "Available".into(),
            Status::Failed(_) => "Failed".into(),
        }
    }

    pub fn hint(&self) -> String {
        match &self.status {
            Status::Off => {
                "Add a url to update.toml in the config folder to check for updates".into()
            }
            Status::Idle => format!(
                "Version {} is installed, press OK to look for a newer one",
                self.current
            ),
            Status::Checking => "Asking the update address".into(),
            Status::UpToDate => format!("Version {} is the newest", self.current),
            Status::Available(v) => format!("Version {v} is out, installed {}", self.current),
            Status::Failed(e) => e.clone(),
        }
    }
}

pub struct FirstFrame {
    path: Option<PathBuf>,
    written: bool,
}

impl FirstFrame {
    pub fn from_env() -> FirstFrame {
        FirstFrame::new(std::env::var_os("TVBENCH_FIRST_FRAME").map(PathBuf::from))
    }

    pub fn new(path: Option<PathBuf>) -> FirstFrame {
        if let Some(path) = &path {
            let _ = std::fs::remove_file(path);
        }
        FirstFrame {
            path,
            written: false,
        }
    }

    pub fn note_render(&mut self, rendered: bool) {
        if rendered {
            self.note_presented();
        }
    }

    pub fn note_presented(&mut self) {
        if self.written {
            return;
        }
        self.written = true;
        if let Some(path) = &self.path {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, b"1\n");
        }
    }
}
