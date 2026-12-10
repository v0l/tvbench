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
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub bouquets: Vec<String>,
    #[serde(default)]
    pub lcn: Option<u32>,
    #[serde(default)]
    pub hd: bool,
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

fn split(path: &Path) -> Option<(PathBuf, String, bool)> {
    let dir = path.parent()?.to_path_buf();
    let stem = path.file_name()?.to_str()?.strip_prefix("tuner-")?.strip_suffix(".json")?;
    Some(match stem.strip_suffix("-guide") {
        Some(id) => (dir, id.to_string(), true),
        None => (dir, stem.to_string(), false),
    })
}

pub fn load_guide_state(guide_path: &Path) -> Option<String> {
    let (dir, id, _) = split(guide_path)?;
    tv_core::store::library_store(&dir).ok()?.guide_state(&id)
}

pub fn save_guide_state(guide_path: &Path, state: &str) -> Result<(), String> {
    let (dir, id, _) =
        split(guide_path).ok_or_else(|| format!("{} is not a guide path", guide_path.display()))?;
    tv_core::store::library_store(&dir)?.save_guide_state(&id, state)
}

pub const EVENTS_PER_SERVICE: usize = 600;

fn kind_text(k: Kind) -> &'static str {
    match k {
        Kind::Tv => "Tv",
        Kind::Radio => "Radio",
    }
}

fn kind_of(text: &str) -> Kind {
    if text == "Radio" { Kind::Radio } else { Kind::Tv }
}

fn to_rows(book: &ChannelBook) -> tv_store::BookRow {
    tv_store::BookRow {
        services: book
            .services
            .iter()
            .map(|s| tv_store::ServiceRow {
                key: s.key.clone(),
                name: s.name.clone(),
                number: s.number,
                kind: kind_text(s.kind).into(),
                scrambled: s.scrambled,
                service_id: s.service_id,
                tune: s.tune.as_ref().and_then(|t| serde_json::to_string(t).ok()),
                pids: serde_json::to_string(&s.pids).unwrap_or_else(|_| "[]".into()),
                url: s.url.clone(),
                provider_name: s.provider.clone(),
                bouquets: serde_json::to_string(&s.bouquets).unwrap_or_else(|_| "[]".into()),
                lcn: s.lcn,
                hd: s.hd,
            })
            .collect(),
        progress: tv_store::ProgressRow {
            plan: book.progress.plan.clone(),
            complete: book.progress.complete,
            done: serde_json::to_string(&book.progress.done).unwrap_or_else(|_| "[]".into()),
            queued: serde_json::to_string(&book.progress.queued).unwrap_or_else(|_| "[]".into()),
        },
        tot_offset_minutes: book.tot_offset_minutes,
    }
}

fn from_rows(rows: tv_store::BookRow) -> ChannelBook {
    ChannelBook {
        services: rows
            .services
            .into_iter()
            .map(|s| Service {
                key: s.key,
                name: s.name,
                number: s.number,
                kind: kind_of(&s.kind),
                scrambled: s.scrambled,
                service_id: s.service_id,
                tune: s.tune.and_then(|t| serde_json::from_str(&t).ok()),
                pids: serde_json::from_str(&s.pids).unwrap_or_default(),
                url: s.url,
                provider: s.provider_name,
                bouquets: serde_json::from_str(&s.bouquets).unwrap_or_default(),
                lcn: s.lcn,
                hd: s.hd,
            })
            .collect(),
        progress: Progress {
            plan: rows.progress.plan,
            done: serde_json::from_str(&rows.progress.done).unwrap_or_default(),
            queued: serde_json::from_str(&rows.progress.queued).unwrap_or_default(),
            complete: rows.progress.complete,
        },
        tot_offset_minutes: rows.tot_offset_minutes,
        favourites: Vec::new(),
    }
}

fn adopt_old_files(dir: &Path, id: &str) {
    let library = match tv_core::store::library_store(dir) {
        Ok(l) => l,
        Err(_) => return,
    };
    if library.has_book(id) {
        return;
    }
    let old = dir.join(format!("tuner-{id}.json"));
    if let Some(book) = std::fs::read_to_string(&old)
        .ok()
        .and_then(|t| serde_json::from_str::<ChannelBook>(&t).ok())
        && library.save_book(id, &to_rows(&book)).is_ok()
    {
        if let Ok(cfg) = tv_core::store::config_store(dir) {
            let _ = cfg.set_favourites(id, &book.favourites);
        }
        tv_core::store::mark_imported(&old);
    }
    let old_guide = dir.join(format!("tuner-{id}-guide.json"));
    if let Some(cache) = std::fs::read_to_string(&old_guide)
        .ok()
        .and_then(|t| serde_json::from_str::<GuideCache>(&t).ok())
        && library.save_guide(id, cache.fetched_at, &event_rows(&cache)).is_ok()
    {
        tv_core::store::mark_imported(&old_guide);
    }
}

fn event_rows(cache: &GuideCache) -> Vec<tv_store::EventRow> {
    cache
        .entries
        .iter()
        .map(|e| tv_store::EventRow {
            service_id: e.service_id,
            start: e.start,
            stop: e.end,
            title: e.title.clone(),
            text: e.text.clone(),
            genre: e.genre.clone(),
            rating: e.rating.clone(),
            crid_series: e.crid_series.clone(),
            crid_episode: e.crid_episode.clone(),
            image_url: e.image_url.clone(),
        })
        .collect()
}

fn nothing_stored(dir: &Path, id: &str) -> bool {
    !dir.join(tv_store::library::FILE).exists()
        && !dir.join(format!("tuner-{id}.json")).exists()
        && !dir.join(format!("tuner-{id}-guide.json")).exists()
}

impl ChannelBook {
    pub fn load(path: &Path) -> ChannelBook {
        let Some((dir, id, false)) = split(path) else {
            return ChannelBook::default();
        };
        if nothing_stored(&dir, &id) {
            return ChannelBook::default();
        }
        adopt_old_files(&dir, &id);
        let Ok(library) = tv_core::store::library_store(&dir) else {
            return ChannelBook::default();
        };
        let mut book = from_rows(library.book(&id));
        if let Ok(cfg) = tv_core::store::config_store(&dir) {
            book.favourites = cfg.favourites(&id);
        }
        book
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let Some((dir, id, false)) = split(path) else {
            return Err(format!("{} is not a channel book", path.display()));
        };
        adopt_old_files(&dir, &id);
        tv_core::store::library_store(&dir)?.save_book(&id, &to_rows(self))?;
        let config = tv_core::store::config_store(&dir)?;
        if config.favourites(&id) != self.favourites {
            config.set_favourites(&id, &self.favourites)?;
        }
        Ok(())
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
    #[serde(default)]
    pub crid_series: String,
    #[serde(default)]
    pub crid_episode: String,
    #[serde(default)]
    pub image_url: String,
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
        let Some((dir, id, true)) = split(path) else {
            return GuideCache::default();
        };
        if nothing_stored(&dir, &id) {
            return GuideCache::default();
        }
        adopt_old_files(&dir, &id);
        let Ok(library) = tv_core::store::library_store(&dir) else {
            return GuideCache::default();
        };
        let (fetched_at, rows) = library.guide(&id);
        GuideCache {
            fetched_at,
            entries: rows
                .into_iter()
                .map(|e| GuideEntry {
                    service_id: e.service_id,
                    start: e.start,
                    end: e.stop,
                    title: e.title,
                    text: e.text,
                    genre: e.genre,
                    rating: e.rating,
                    crid_series: e.crid_series,
                    crid_episode: e.crid_episode,
                    image_url: e.image_url,
                })
                .collect(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let Some((dir, id, true)) = split(path) else {
            return Err(format!("{} is not a guide cache", path.display()));
        };
        adopt_old_files(&dir, &id);
        tv_core::store::library_store(&dir)?.save_guide(&id, self.fetched_at, &event_rows(self))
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
        let mut seen: std::collections::HashMap<u16, usize> = std::collections::HashMap::new();
        self.entries.retain(|e| {
            let n = seen.entry(e.service_id).or_insert(0);
            *n += 1;
            *n <= EVENTS_PER_SERVICE
        });
        self.fetched_at = now;
    }
}
