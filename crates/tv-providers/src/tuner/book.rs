use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::Tune;
use super::mpegts::ServiceKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Tv,
    Radio,
}

impl From<ServiceKind> for Option<Kind> {
    fn from(k: ServiceKind) -> Self {
        match k {
            ServiceKind::Tv => Some(Kind::Tv),
            ServiceKind::Radio => Some(Kind::Radio),
            ServiceKind::Data => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Service {
    pub key: String,
    pub name: String,
    pub number: u32,
    pub kind: Kind,
    pub scrambled: bool,
    pub service_id: u16,
    #[serde(default)]
    pub tune: Option<Tune>,
    #[serde(default)]
    pub pids: Vec<u16>,
    #[serde(default)]
    pub url: Option<String>,
}

impl Service {
    pub fn playable(&self) -> bool {
        !self.scrambled
    }

    pub fn reason(&self) -> Option<&'static str> {
        self.scrambled
            .then_some("Encrypted, needs a card or subscription this box cannot read")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub plan: String,
    pub done: Vec<(u32, String)>,
    pub queued: Vec<Tune>,
    pub complete: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelBook {
    #[serde(default)]
    pub services: Vec<Service>,
    #[serde(default)]
    pub progress: Progress,
    #[serde(default)]
    pub tot_offset_minutes: Option<i32>,
    #[serde(default)]
    pub favourites: Vec<String>,
}

static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn set_dir(dir: Option<PathBuf>) {
    *DIR.lock().unwrap() = dir;
}

pub fn dir() -> PathBuf {
    if let Some(d) = DIR.lock().unwrap().clone() {
        return d;
    }
    if let Ok(d) = std::env::var("TVBENCH_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| Path::new(&h).join(".config")))
        .unwrap_or_else(|_| PathBuf::from("/etc"));
    base.join("tvbench")
}

pub fn path_for(id: &str) -> PathBuf {
    dir().join(format!("tuner-{id}.json"))
}

impl ChannelBook {
    pub fn load(path: &Path) -> ChannelBook {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn playable(&self) -> impl Iterator<Item = &Service> {
        self.services.iter().filter(|s| s.playable())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GuideEntry {
    pub service_id: u16,
    pub start: i64,
    pub end: i64,
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub rating: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GuideCache {
    pub fetched_at: i64,
    pub entries: Vec<GuideEntry>,
}

pub fn guide_path_for(id: &str) -> PathBuf {
    dir().join(format!("tuner-{id}-guide.json"))
}

impl GuideCache {
    pub fn load(path: &Path) -> GuideCache {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn merge(&mut self, fresh: Vec<GuideEntry>, now: i64) {
        for e in fresh {
            match self
                .entries
                .iter_mut()
                .find(|x| x.service_id == e.service_id && x.start == e.start)
            {
                Some(x) => *x = e,
                None => self.entries.push(e),
            }
        }
        self.entries.retain(|e| e.end > now - 3600);
        self.entries.sort_by_key(|e| (e.service_id, e.start));
        self.fetched_at = now;
    }
}
