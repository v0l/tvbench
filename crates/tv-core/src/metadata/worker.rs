use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use tv_store::work::{PRIORITY_BROWSED, WorkRow};
use tv_store::{LibraryStore, WorkCounts};

use super::enricher::ProgrammeOutcome;
use super::enricher::{Enricher, Outcome, Subject, modes_of};
use super::programme::{ProgrammeQuery, cache_key, kind_of};
use super::service::*;
use crate::media::{ImageKind, MediaId};

pub const LEASE_SECS: i64 = 120;
pub const MAX_ATTEMPTS: i64 = 6;
pub const BACKOFF_BASE_SECS: i64 = 30;
pub const BACKOFF_CAP_SECS: i64 = 3600;
pub const NETWORK_RETRY_SECS: i64 = 30;
pub const DAY_SECS: i64 = 86_400;
pub const DEFAULT_BUDGET_TMDB: u32 = 20_000;
pub const DEFAULT_BUDGET_TVDB: u32 = 5_000;
pub const IN_FLIGHT: usize = 1;
pub const LOW_CONFIDENCE: &str = "low confidence";

fn warn_store(r: Result<(), String>) {
    if let Err(e) = r {
        log::warn!("image not stored: {e}");
    }
}

pub fn default_budget(service: &str) -> u32 {
    match service {
        TMDB => DEFAULT_BUDGET_TMDB,
        _ => DEFAULT_BUDGET_TVDB,
    }
}

pub fn budget_of(config: &tv_store::ConfigStore, service: &str) -> u32 {
    config
        .setting(&tv_store::settings::METADATA_BUDGET)
        .get(service)
        .copied()
        .unwrap_or_else(|| default_budget(service))
}

pub fn backoff_secs(key: &str, attempts: i64) -> i64 {
    let n = attempts.clamp(1, 12) as u32;
    let base = (BACKOFF_BASE_SECS << (n - 1)).min(BACKOFF_CAP_SECS);
    let h = crate::media::fnv(&format!("{key}:{attempts}"));
    let spread = (h % 51) as i64 + 75;
    (base * spread / 100).clamp(1, BACKOFF_CAP_SECS)
}

pub trait Conditions: Send + Sync {
    fn playing(&self) -> bool;
    fn network_up(&self) -> bool {
        true
    }
    fn metered(&self) -> bool {
        false
    }
    fn on_battery(&self) -> bool {
        false
    }
}

pub struct Unrestricted;

impl Conditions for Unrestricted {
    fn playing(&self) -> bool {
        false
    }
}

pub trait ImageSink: Send + Sync {
    fn has(&self, url: &str, kind: ImageKind) -> bool;
    fn store(&self, url: &str, kind: ImageKind, bytes: &[u8]) -> Result<(), String>;
}

pub struct NoImages;

impl ImageSink for NoImages {
    fn has(&self, _: &str, _: ImageKind) -> bool {
        true
    }
    fn store(&self, _: &str, _: ImageKind, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
}

pub trait LogoSet: Send + Sync {
    fn url(&self, channel_key: &str) -> Option<String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Idle,
    Paused,
    Playing,
    Metered,
    Battery,
    NetworkDown,
    Budget,
    Backoff,
}

impl Gate {
    pub fn label(self) -> &'static str {
        match self {
            Gate::Idle => "Idle",
            Gate::Paused => "Paused",
            Gate::Playing => "Waiting while you watch",
            Gate::Metered => "Waiting, connection is metered",
            Gate::Battery => "Waiting, on battery",
            Gate::NetworkDown => "Waiting for the network",
            Gate::Budget => "Daily request budget used",
            Gate::Backoff => "Waiting, a service asked for a pause",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tick {
    Worked,
    Gated(Gate),
    Idle { next_due: Option<i64> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub gate: Gate,
    pub current: Option<String>,
    pub counts: WorkCounts,
    pub used_today: BTreeMap<String, u32>,
    pub budget: BTreeMap<String, u32>,
}

pub struct Metered {
    inner: Arc<dyn MetadataService>,
    library: LibraryStore,
    config: tv_store::ConfigStore,
    clock: super::enricher::Clock,
}

impl Metered {
    pub fn wrap(
        inner: Arc<dyn MetadataService>,
        library: LibraryStore,
        config: tv_store::ConfigStore,
        clock: super::enricher::Clock,
    ) -> Arc<dyn MetadataService> {
        Arc::new(Metered {
            inner,
            library,
            config,
            clock,
        })
    }

    fn spend(&self) -> MetadataResult<()> {
        let day = (self.clock)() / DAY_SECS;
        let id = self.inner.id();
        if self.library.budget_used(id, day) >= budget_of(&self.config, id) {
            return Err(MetadataError::BudgetSpent);
        }
        let _ = self.library.budget_add(id, day, 1);
        Ok(())
    }
}

impl MetadataService for Metered {
    fn id(&self) -> &'static str {
        self.inner.id()
    }
    fn name(&self) -> &'static str {
        self.inner.name()
    }
    fn attribution(&self) -> &'static str {
        self.inner.attribution()
    }
    fn search(
        &self,
        kind: SearchKind,
        title: &str,
        year: Option<u16>,
    ) -> MetadataResult<Vec<Candidate>> {
        self.spend()?;
        self.inner.search(kind, title, year)
    }
    fn fetch(&self, kind: SearchKind, id: &str) -> MetadataResult<Metadata> {
        self.spend()?;
        self.inner.fetch(kind, id)
    }
    fn episode(&self, show: &str, season: u32, episode: u32) -> MetadataResult<EpisodeMeta> {
        self.spend()?;
        self.inner.episode(show, season, episode)
    }
    fn image(&self, url: &str, kind: ImageKind) -> MetadataResult<Vec<u8>> {
        self.spend()?;
        self.inner.image(url, kind)
    }
    fn find_imdb(&self, kind: SearchKind, imdb: &str) -> MetadataResult<Option<Candidate>> {
        self.spend()?;
        self.inner.find_imdb(kind, imdb)
    }
    fn test(&self) -> MetadataResult<String> {
        self.inner.test()
    }
}

pub type ByteFetch = Arc<dyn Fn(&str) -> MetadataResult<Vec<u8>> + Send + Sync>;

pub struct Worker {
    enricher: Enricher,
    library: LibraryStore,
    conditions: Arc<dyn Conditions>,
    images: Arc<dyn ImageSink>,
    logos: Option<Arc<dyn LogoSet>>,
    fetcher: Option<ByteFetch>,
    hold: HashMap<String, i64>,
    network_until: i64,
    budget_until: i64,
    status: Arc<Mutex<Option<String>>>,
    last_gate: Gate,
}

pub fn logo_key(channel_key: &str) -> String {
    format!("logo:{channel_key}")
}

impl Worker {
    pub fn new(
        enricher: &Enricher,
        conditions: Arc<dyn Conditions>,
        images: Arc<dyn ImageSink>,
    ) -> Worker {
        let library = enricher.library().clone();
        let config = enricher.config().clone();
        let clock = enricher.clock();
        let metered = enricher.metered({
            let (l, c, k) = (library.clone(), config, clock);
            move |s| Metered::wrap(s, l.clone(), c.clone(), k.clone())
        });
        Worker {
            enricher: metered,
            library,
            conditions,
            images,
            logos: None,
            fetcher: None,
            hold: HashMap::new(),
            network_until: 0,
            budget_until: 0,
            status: Arc::new(Mutex::new(None)),
            last_gate: Gate::Idle,
        }
    }

    pub fn with_fetcher(mut self, f: ByteFetch) -> Worker {
        self.fetcher = Some(f);
        self
    }

    pub fn with_logos(mut self, logos: Arc<dyn LogoSet>) -> Worker {
        self.logos = Some(logos);
        self
    }

    pub fn current(&self) -> Option<String> {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn gate(&self) -> Gate {
        self.last_gate
    }

    fn now(&self) -> i64 {
        (self.enricher.clock())()
    }

    pub fn paused(&self) -> bool {
        self.enricher
            .config()
            .setting(&tv_store::settings::METADATA_PAUSED)
    }

    pub fn set_paused(&self, paused: bool) {
        let _ = self
            .enricher
            .config()
            .set_setting(&tv_store::settings::METADATA_PAUSED, &paused);
    }

    pub fn status(&self) -> Status {
        let day = self.now() / DAY_SECS;
        let mut used = BTreeMap::new();
        let mut budget = BTreeMap::new();
        for s in [TMDB, TVDB] {
            used.insert(s.to_string(), self.library.budget_used(s, day));
            budget.insert(s.to_string(), budget_of(self.enricher.config(), s));
        }
        Status {
            gate: self.last_gate,
            current: self.current(),
            counts: self.library.work_counts(),
            used_today: used,
            budget,
        }
    }

    fn active_sources(&self, now: i64) -> Vec<String> {
        modes_of(self.enricher.config())
            .into_iter()
            .filter(|(_, m)| {
                Mode::parse(m)
                    .services()
                    .iter()
                    .any(|s| self.hold.get(*s).is_none_or(|u| *u <= now))
            })
            .filter(|(_, m)| Mode::parse(m) != Mode::Off)
            .map(|(s, _)| s)
            .collect()
    }

    fn gate_now(&self, now: i64) -> Option<Gate> {
        if self.paused() {
            return Some(Gate::Paused);
        }
        let while_playing = self
            .enricher
            .config()
            .setting(&tv_store::settings::METADATA_WHILE_PLAYING);
        if self.conditions.playing() && !while_playing {
            return Some(Gate::Playing);
        }
        if self.conditions.metered() {
            return Some(Gate::Metered);
        }
        if self.conditions.on_battery() {
            return Some(Gate::Battery);
        }
        if !self.conditions.network_up() || now < self.network_until {
            return Some(Gate::NetworkDown);
        }
        if now < self.budget_until {
            return Some(Gate::Budget);
        }
        None
    }

    pub fn tick(&mut self) -> Tick {
        let now = self.now();
        if let Some(g) = self.gate_now(now) {
            self.last_gate = g;
            return Tick::Gated(g);
        }
        let sources = self.active_sources(now);
        let any_on = modes_of(self.enricher.config())
            .values()
            .any(|m| Mode::parse(m) != Mode::Off);
        let row = if sources.is_empty() {
            None
        } else {
            self.library
                .work_lease(&sources, now, LEASE_SECS)
                .ok()
                .flatten()
        };
        let Some(row) = row else {
            self.last_gate = if any_on && sources.is_empty() {
                Gate::Backoff
            } else {
                Gate::Idle
            };
            *self.status.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return Tick::Idle {
                next_due: self.library.work_next_due(&sources),
            };
        };
        self.last_gate = Gate::Idle;
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = Some(row.key.clone());
        self.run(&row, now);
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Tick::Worked
    }

    fn run(&mut self, row: &WorkRow, now: i64) {
        let result = match row.kind.as_str() {
            "logo" => self.run_logo(row),
            "programme" => self.run_programme(row),
            _ => self.run_item(row),
        };
        let done = self.now();
        match &result {
            Ok(Finished::Done(_)) => log::debug!("metadata {} {} done", row.kind, row.source),
            Ok(Finished::Skipped(reason, _)) => {
                log::debug!("metadata {} {} skipped: {reason}", row.kind, row.source)
            }
            Err(e) => log::warn!(
                "metadata {} {} attempt {} failed: {e}",
                row.kind,
                row.source,
                row.attempts
            ),
        }
        match result {
            Ok(Finished::Done(detail)) => {
                if let Err(e) = self.library.work_done(row.id, &detail, done) {
                    log::warn!("metadata work row not marked done: {e}");
                }
            }
            Ok(Finished::Skipped(reason, detail)) => {
                if let Err(e) = self.library.work_skip(row.id, &reason, &detail, done) {
                    log::warn!("metadata work row not marked skipped: {e}");
                }
            }
            Err(e) => self.handle_error(row, e, now),
        }
    }

    fn handle_error(&mut self, row: &WorkRow, e: MetadataError, now: i64) {
        let mode = super::enricher::mode_of(self.enricher.config(), &row.source);
        let text = e.to_string();
        match e {
            MetadataError::Offline | MetadataError::Timeout => {
                log::info!("metadata offline, retry in {NETWORK_RETRY_SECS} s");
                self.network_until = now + NETWORK_RETRY_SECS;
                let _ = self
                    .library
                    .work_park(row.id, now + NETWORK_RETRY_SECS, now);
            }
            MetadataError::BudgetSpent => {
                let tomorrow = (now / DAY_SECS + 1) * DAY_SECS;
                log::info!("metadata daily budget spent, parked until tomorrow");
                self.budget_until = tomorrow;
                let _ = self.library.work_park(row.id, tomorrow, now);
            }
            MetadataError::RateLimited { retry_after_secs } => {
                let wait = retry_after_secs
                    .map(i64::from)
                    .unwrap_or_else(|| backoff_secs(&row.key, row.attempts));
                log::warn!(
                    "metadata rate limited (429), holding {} for {wait} s",
                    mode.services().join(", ")
                );
                for s in mode.services() {
                    self.hold.insert((*s).to_string(), now + wait);
                }
                self.retry_or_fail(row, &text, now + wait, now);
            }
            MetadataError::ServerError(_) => {
                let wait = backoff_secs(&row.key, row.attempts);
                self.retry_or_fail(row, &text, now + wait, now);
            }
            other => {
                let _ = self.library.work_fail(row.id, &other.to_string(), now);
            }
        }
    }

    fn retry_or_fail(&self, row: &WorkRow, text: &str, next: i64, now: i64) {
        if row.attempts >= MAX_ATTEMPTS {
            let _ = self.library.work_fail(row.id, text, now);
        } else {
            let _ = self.library.work_retry(row.id, text, next, now);
        }
    }

    fn run_item(&self, row: &WorkRow) -> Result<Finished, MetadataError> {
        let subject: Subject =
            serde_json::from_str(&row.payload).map_err(|_| MetadataError::Malformed)?;
        let id = MediaId::parse(&row.key).ok_or(MetadataError::Malformed)?;
        let (mut item, show) = subject.item(id);
        match self
            .enricher
            .enrich(&row.source, &mut item, show.as_ref(), true)
        {
            Outcome::Filled { service, id } => {
                self.fetch_images(&item, &service)?;
                Ok(Finished::Done(format!("{service}:{id}")))
            }
            Outcome::Unmatched { candidates } => {
                let detail = serde_json::to_string(&candidates).unwrap_or_default();
                Ok(Finished::Skipped(LOW_CONFIDENCE.into(), detail))
            }
            Outcome::Skipped => Ok(Finished::Skipped("nothing to fill".into(), String::new())),
            Outcome::Off => Ok(Finished::Skipped("off".into(), String::new())),
            Outcome::Pending => Err(MetadataError::Other("still pending".into())),
            Outcome::Failed(e) => Err(e),
        }
    }

    fn fetch_images(
        &self,
        item: &crate::media::MediaItem,
        service: &str,
    ) -> Result<(), MetadataError> {
        let Some(svc) = self.enricher.service(service) else {
            return Ok(());
        };
        for img in &item.artwork {
            let Some(url) = &img.url else { continue };
            if img.kind == ImageKind::Logo || self.images.has(url, img.kind) {
                continue;
            }
            match svc.image(url, img.kind) {
                Ok(bytes) => {
                    warn_store(self.images.store(url, img.kind, &bytes));
                }
                Err(
                    e @ (MetadataError::Offline
                    | MetadataError::Timeout
                    | MetadataError::BudgetSpent
                    | MetadataError::RateLimited { .. }
                    | MetadataError::ServerError(_)),
                ) => return Err(e),
                Err(_) => {}
            }
        }
        Ok(())
    }

    fn run_logo(&self, row: &WorkRow) -> Result<Finished, MetadataError> {
        let channel = if row.payload.is_empty() {
            row.key.strip_prefix("logo:").unwrap_or(&row.key)
        } else {
            row.payload.as_str()
        };
        let Some(url) = self.logos.as_ref().and_then(|l| l.url(channel)) else {
            return Ok(Finished::Skipped("no logo".into(), String::new()));
        };
        if self.images.has(&url, ImageKind::Logo) {
            return Ok(Finished::Done(url));
        }
        let bytes = self.logo_bytes(&url)?;
        warn_store(self.images.store(&url, ImageKind::Logo, &bytes));
        Ok(Finished::Done(url))
    }

    fn logo_bytes(&self, url: &str) -> MetadataResult<Vec<u8>> {
        match &self.fetcher {
            Some(f) => f(url),
            None => [TMDB, TVDB]
                .iter()
                .find_map(|s| self.enricher.service(s))
                .ok_or(MetadataError::NoKey)?
                .image(url, ImageKind::Logo),
        }
    }

    fn run_programme(&self, row: &WorkRow) -> Result<Finished, MetadataError> {
        let q: ProgrammeQuery =
            serde_json::from_str(&row.payload).map_err(|_| MetadataError::Malformed)?;
        match self.enricher.programme(&row.source, &q, true) {
            ProgrammeOutcome::Found(info) => {
                for (url, kind) in [
                    (&info.poster_url, ImageKind::Poster),
                    (&info.backdrop_url, ImageKind::Backdrop),
                    (&info.still_url, ImageKind::Thumb),
                ] {
                    let Some(url) = url else { continue };
                    if self.images.has(url, kind) {
                        continue;
                    }
                    if let Some(svc) = self.enricher.service(match info.service.as_str() {
                        "TheTVDB" => TVDB,
                        _ => TMDB,
                    }) {
                        match svc.image(url, kind) {
                            Ok(b) => {
                                warn_store(self.images.store(url, kind, &b));
                            }
                            Err(e @ (MetadataError::Offline | MetadataError::Timeout)) => {
                                return Err(e);
                            }
                            Err(_) => {}
                        }
                    }
                }
                Ok(Finished::Done(info.title.clone()))
            }
            ProgrammeOutcome::NoMatch => {
                Ok(Finished::Skipped(LOW_CONFIDENCE.into(), String::new()))
            }
            ProgrammeOutcome::Skipped => Ok(Finished::Skipped(
                "nothing to look up".into(),
                String::new(),
            )),
            ProgrammeOutcome::Off => Ok(Finished::Skipped("off".into(), String::new())),
            ProgrammeOutcome::Pending => Err(MetadataError::Other("still pending".into())),
            ProgrammeOutcome::Failed(e) => Err(e),
        }
    }
}

enum Finished {
    Done(String),
    Skipped(String, String),
}

impl Enricher {
    pub fn queue_programme(&self, source: &str, q: &ProgrammeQuery, priority: i64) -> bool {
        if self.mode(source) == Mode::Off || kind_of(q).is_none() {
            return false;
        }
        let Ok(payload) = serde_json::to_string(q) else {
            return false;
        };
        self.library()
            .work_push(
                source,
                &cache_key(q),
                "programme",
                priority,
                &payload,
                (self.clock())(),
            )
            .unwrap_or(false)
    }

    pub fn queue_logos(&self, source: &str, names: &[String]) -> usize {
        if self.mode(source) == Mode::Off {
            return 0;
        }
        let rows: Vec<(String, String)> = names
            .iter()
            .map(|n| (logo_key(&crate::channel_logo::channel_key(n)), n.clone()))
            .collect();
        self.library()
            .work_push_many(source, &rows, "logo", PRIORITY_BROWSED, (self.clock())())
            .unwrap_or(0)
    }

    pub fn queue_logo(&self, source: &str, channel_key: &str) -> bool {
        self.queue_logos(source, &[channel_key.to_string()]) > 0
    }
}
