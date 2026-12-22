use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use tv_update::version::is_newer;
use tv_update::webos::{Fetch, Installer, Offer};

use crate::jobs::Job;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Confirm(String),
    Installing(String),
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
    let status = match fetch(url) {
        Ok(body) => evaluate(current, &body),
        Err(e) => Status::Failed(short(&e)),
    };
    log::info!(
        "update check at {}: {status:?}",
        tv_core::redact::host_only(url)
    );
    status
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
    job: Option<Job<(Status, Option<Offer>)>>,
    webos: Option<WebosChannel>,
}

struct WebosChannel {
    feed: String,
    data_dir: PathBuf,
    offer: Option<Offer>,
    fetch: Arc<dyn Fetch + Send + Sync>,
    installer: Arc<dyn Installer + Send + Sync>,
}

fn webos_check(fetch: &dyn Fetch, feed: &str, current: &str) -> (Status, Option<Offer>) {
    let out = match fetch
        .text(feed)
        .map_err(|e| short(&e))
        .and_then(|body| tv_update::webos::parse_feed(current, body.as_bytes()))
    {
        Ok(Some(offer)) => (Status::Available(offer.version.clone()), Some(offer)),
        Ok(None) => (Status::UpToDate, None),
        Err(e) => (Status::Failed(short(&e)), None),
    };
    log::info!(
        "webOS update check at {}: {:?}",
        tv_core::redact::host_only(feed),
        out.0
    );
    out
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
            webos: None,
        }
    }

    pub fn webos(
        feed: String,
        data_dir: PathBuf,
        fetch: Arc<dyn Fetch + Send + Sync>,
        installer: Arc<dyn Installer + Send + Sync>,
    ) -> UpdateCheck {
        let mut check = UpdateCheck::new(Some(feed.clone()));
        check.webos = Some(WebosChannel {
            feed,
            data_dir,
            offer: None,
            fetch,
            installer,
        });
        check
    }

    pub fn is_webos(&self) -> bool {
        self.webos.is_some()
    }

    pub fn press(&mut self) -> Result<String, String> {
        if self.webos.is_none() {
            return if self.start() {
                Ok("Checking for updates".into())
            } else {
                Err("No update address is set".into())
            };
        }
        match self.status.clone() {
            Status::Checking | Status::Installing(_) => Err("Busy, wait a moment".into()),
            Status::Available(v) => {
                self.status = Status::Confirm(v);
                Ok("Press OK again to install the update".into())
            }
            Status::Confirm(v) => {
                self.start_install(v);
                Ok("Downloading the update".into())
            }
            _ => {
                self.start();
                Ok("Checking for updates".into())
            }
        }
    }

    fn start_install(&mut self, version: String) {
        let Some(w) = &self.webos else {
            return;
        };
        let Some(offer) = w.offer.clone() else {
            self.status = Status::Failed("No update to install".into());
            return;
        };
        let (fetch, installer, dir) = (w.fetch.clone(), w.installer.clone(), w.data_dir.clone());
        let current = self.current.clone();
        self.status = Status::Installing(version);
        self.job = Some(Job::spawn(
            Duration::from_secs(900),
            move |_| match tv_update::webos::apply(&*fetch, &*installer, &dir, &offer, &current) {
                Ok(()) => (Status::Installing(offer.version.clone()), None),
                Err(e) => (Status::Failed(short(&e.to_string())), None),
            },
        ));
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
        if let Some(w) = &self.webos {
            let fetch = w.fetch.clone();
            let feed = w.feed.clone();
            self.job = Some(Job::spawn(Duration::from_secs(25), move |_| {
                webos_check(&*fetch, &feed, &current)
            }));
            return true;
        }
        self.job = Some(Job::spawn(Duration::from_secs(25), move |_| {
            (check(&url, &current, &crate::textures::http_get), None)
        }));
        true
    }

    pub fn poll(&mut self) {
        let Some(job) = &mut self.job else {
            return;
        };
        match job.poll() {
            Some((status, offer)) => {
                if let Some(w) = &mut self.webos
                    && offer.is_some()
                {
                    w.offer = offer;
                }
                if matches!(self.status, Status::Installing(_))
                    && matches!(status, Status::Installing(_))
                {
                    self.job = None;
                    return;
                }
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
            Status::Available(_) if self.webos.is_some() => "Update available".into(),
            Status::Available(_) => "Available".into(),
            Status::Confirm(_) => "Press OK to install".into(),
            Status::Installing(_) => "Installing".into(),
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
            Status::Confirm(v) => format!("Install {v}, the old version stays until it starts"),
            Status::Installing(v) => format!("Installing {v}, the app restarts when done"),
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
