use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tv_store::{ConfigStore, LibraryStore};

use super::programme::*;
use super::release::{HintService, Parsed, parse_release_name};
use super::service::*;
use crate::media::{Image, ImageKind, MediaId, MediaItem, MediaKind, fnv};
use crate::text_match;

pub const OVERRIDE_SCOPE: &str = "metadata";
pub const JOB_KIND: &str = "enrich";
pub const DEFAULT_THRESHOLD: u8 = 85;
pub const SEARCH_TTL: i64 = 7 * 86_400;
pub const EMPTY_SEARCH_TTL: i64 = 86_400;
pub const META_TTL: i64 = 30 * 86_400;
pub const AMBIGUITY_MARGIN: u8 = 5;

pub type Services = Arc<dyn Fn(&str) -> Option<Arc<dyn MetadataService>> + Send + Sync>;
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    })
}

pub fn confidence(title: &str, year: Option<u16>, cand: &Candidate) -> u8 {
    let a = text_match::normalize(title);
    let b = text_match::normalize(&cand.title);
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    if text_match::score(&a, &b).is_none() {
        return 0;
    }
    let longest = a.chars().count().max(b.chars().count()) as f64;
    let dist = text_match::damerau_levenshtein(&a, &b) as f64;
    let mut c = (100.0 * (1.0 - dist / longest)).round() as i32;
    c += match (year, cand.year) {
        (Some(x), Some(y)) => match x.abs_diff(y) {
            0 => 0,
            1 => -4,
            _ => -35,
        },
        _ => -8,
    };
    c.clamp(0, 100) as u8
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Off,
    Skipped,
    Pending,
    Filled { service: String, id: String },
    Unmatched { candidates: Vec<(Candidate, u8)> },
    Failed(MetadataError),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProgrammeOutcome {
    Off,
    Skipped,
    Pending,
    NoMatch,
    Found(Box<ProgrammeInfo>),
    Failed(MetadataError),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShowRef {
    pub key: String,
    pub title: String,
    pub year: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub service: String,
    pub kind: SearchKind,
    pub id: String,
}

impl Choice {
    fn encode(&self) -> String {
        format!("{}:{}:{}", self.service, self.kind.key(), self.id)
    }

    fn decode(s: &str) -> Option<Choice> {
        let mut it = s.splitn(3, ':');
        let service = it.next()?.to_string();
        let kind = match it.next()? {
            "movie" => SearchKind::Movie,
            "tv" => SearchKind::Tv,
            _ => return None,
        };
        let id = it.next()?.to_string();
        (!service.is_empty() && !id.is_empty()).then_some(Choice { service, kind, id })
    }
}

#[derive(Clone)]
pub struct Enricher {
    config: ConfigStore,
    library: LibraryStore,
    services: Services,
    clock: Clock,
}

pub fn modes_of(config: &ConfigStore) -> std::collections::BTreeMap<String, String> {
    config.setting(&tv_store::settings::METADATA_SOURCES)
}

pub fn mode_of(config: &ConfigStore, source: &str) -> Mode {
    modes_of(config)
        .get(source)
        .map(|s| Mode::parse(s))
        .unwrap_or_default()
}

pub fn set_mode(config: &ConfigStore, source: &str, mode: Mode) -> Result<(), String> {
    let mut m = modes_of(config);
    if mode == Mode::Off {
        m.remove(source);
    } else {
        m.insert(source.to_string(), mode.key().to_string());
    }
    config.set_setting(&tv_store::settings::METADATA_SOURCES, &m)
}

pub fn threshold_of(config: &ConfigStore) -> u8 {
    config
        .setting(&tv_store::settings::METADATA_THRESHOLD)
        .clamp(1, 100)
}

pub fn queue_priority() -> i64 {
    tv_store::work::PRIORITY_BROWSED
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShowSubject {
    pub key: String,
    pub title: String,
    pub year: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Subject {
    pub kind: MediaKind,
    pub title: String,
    pub year: Option<u16>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub show: Option<ShowSubject>,
}

impl Subject {
    pub fn of(item: &MediaItem, show: Option<&ShowRef>) -> Subject {
        Subject {
            kind: item.kind.clone(),
            title: item.title.clone(),
            year: item.year,
            season: item.season_number,
            episode: item.episode_number,
            show: show.map(|s| ShowSubject {
                key: s.key.clone(),
                title: s.title.clone(),
                year: s.year,
            }),
        }
    }

    pub fn programme(title: &str, year: Option<u16>, tv: bool) -> Subject {
        Subject {
            kind: if tv {
                MediaKind::Show
            } else {
                MediaKind::Movie
            },
            title: title.to_string(),
            year,
            season: None,
            episode: None,
            show: None,
        }
    }

    pub fn item(&self, id: MediaId) -> (MediaItem, Option<ShowRef>) {
        let mut item = MediaItem::new(id, self.kind.clone(), self.title.clone());
        item.year = self.year;
        item.season_number = self.season;
        item.episode_number = self.episode;
        let show = self.show.as_ref().map(|s| ShowRef {
            key: s.key.clone(),
            title: s.title.clone(),
            year: s.year,
        });
        (item, show)
    }
}

fn needs(item: &MediaItem) -> bool {
    item.overview.is_none()
        || item
            .artwork
            .iter()
            .all(|i| i.kind != ImageKind::Poster || i.url.is_none())
}

fn search_kind(kind: &MediaKind) -> Option<SearchKind> {
    match kind {
        MediaKind::Movie => Some(SearchKind::Movie),
        MediaKind::Show | MediaKind::Anime | MediaKind::Episode => Some(SearchKind::Tv),
        _ => None,
    }
}

impl Enricher {
    pub fn new(
        config: ConfigStore,
        library: LibraryStore,
        services: Services,
        clock: Clock,
    ) -> Enricher {
        Enricher {
            config,
            library,
            services,
            clock,
        }
    }

    pub fn config(&self) -> &ConfigStore {
        &self.config
    }

    pub fn library(&self) -> &LibraryStore {
        &self.library
    }

    pub fn mode(&self, source: &str) -> Mode {
        mode_of(&self.config, source)
    }

    pub fn threshold(&self) -> u8 {
        threshold_of(&self.config)
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    pub fn metered(
        &self,
        wrap: impl Fn(Arc<dyn MetadataService>) -> Arc<dyn MetadataService> + Send + Sync + 'static,
    ) -> Enricher {
        let inner = self.services.clone();
        Enricher {
            config: self.config.clone(),
            library: self.library.clone(),
            services: Arc::new(move |id| inner(id).map(&wrap)),
            clock: self.clock.clone(),
        }
    }

    pub fn queue_items(&self, source: &str, items: &[MediaItem], priority: i64) -> usize {
        let rows: Vec<(String, String)> = items
            .iter()
            .filter(|i| {
                search_kind(&i.kind).is_some()
                    && i.kind != MediaKind::Episode
                    && needs(i)
                    && i.metadata_from.is_none()
            })
            .filter_map(|i| {
                serde_json::to_string(&Subject::of(i, None))
                    .ok()
                    .map(|p| (i.id.to_string(), p))
            })
            .collect();
        if self.mode(source) == Mode::Off || rows.is_empty() {
            return 0;
        }
        let _ = self.library.work_boost(
            source,
            &rows.iter().map(|r| r.0.clone()).collect::<Vec<_>>(),
            priority,
        );
        self.library
            .work_push_many(source, &rows, "item", priority, self.now())
            .unwrap_or(0)
    }

    pub fn queue_item(&self, source: &str, item: &MediaItem, priority: i64) -> bool {
        if self.mode(source) == Mode::Off
            || search_kind(&item.kind).is_none()
            || item.kind == MediaKind::Episode
            || !needs(item)
            || item.metadata_from.is_some()
        {
            return false;
        }
        let Ok(payload) = serde_json::to_string(&Subject::of(item, None)) else {
            return false;
        };
        self.library
            .work_push(
                source,
                &item.id.to_string(),
                "item",
                priority,
                &payload,
                self.now(),
            )
            .unwrap_or(false)
    }

    pub fn fill_from_cache(&self, item: &mut MediaItem) -> bool {
        let source = item.id.provider.clone();
        item.kind != MediaKind::Episode
            && matches!(
                self.enrich(&source, item, None, false),
                Outcome::Filled { .. }
            )
    }

    pub fn service(&self, id: &str) -> Option<Arc<dyn MetadataService>> {
        (self.services)(id)
    }

    pub fn clock(&self) -> Clock {
        self.clock.clone()
    }

    fn queue(&self, source: &str, item: &MediaItem, show: Option<&ShowRef>) {
        let subject = Subject::of(item, show);
        let Ok(payload) = serde_json::to_string(&subject) else {
            return;
        };
        let _ = self.library.work_push(
            source,
            &item.id.to_string(),
            "item",
            queue_priority(),
            &payload,
            self.now(),
        );
    }

    pub fn choice(&self, key: &str) -> Option<Option<Choice>> {
        let v = self.config.override_of(OVERRIDE_SCOPE, key)?;
        if v == "none" {
            return Some(None);
        }
        Choice::decode(&v).map(Some)
    }

    pub fn choose(&self, key: &str, choice: &Choice) -> Result<(), String> {
        self.config
            .set_override(OVERRIDE_SCOPE, key, &choice.encode())
    }

    pub fn choose_none(&self, key: &str) -> Result<(), String> {
        self.config.set_override(OVERRIDE_SCOPE, key, "none")
    }

    pub fn forget_choice(&self, key: &str) -> Result<(), String> {
        self.config.remove_override(OVERRIDE_SCOPE, key)
    }

    fn cached<T: for<'a> Deserialize<'a>>(
        &self,
        service: &str,
        kind: &str,
        key: &str,
    ) -> Option<(T, bool)> {
        let e = self.library.get_entry(service, kind, key)?;
        let v = serde_json::from_str(&e.body).ok()?;
        Some((v, e.fresh(self.now())))
    }

    fn store<T: Serialize>(&self, service: &str, kind: &str, key: &str, v: &T, ttl: i64) {
        if let Ok(body) = serde_json::to_string(v) {
            let _ = self
                .library
                .put_entry(service, kind, key, &body, ttl, self.now());
        }
    }

    fn search_cached(
        &self,
        svc: &Arc<dyn MetadataService>,
        kind: SearchKind,
        title: &str,
        year: Option<u16>,
        network: bool,
    ) -> Result<Option<Vec<Candidate>>, MetadataError> {
        let key = format!(
            "{}:{}:{}",
            kind.key(),
            text_match::normalize(title),
            year.unwrap_or(0)
        );
        let hit: Option<(Vec<Candidate>, bool)> = self.cached(svc.id(), "search", &key);
        if let Some((c, true)) = &hit {
            return Ok(Some(c.clone()));
        }
        if !network {
            return Ok(hit.map(|(c, _)| c));
        }
        match svc.search(kind, title, year) {
            Ok(list) => {
                let ttl = if list.is_empty() {
                    EMPTY_SEARCH_TTL
                } else {
                    SEARCH_TTL
                };
                self.store(svc.id(), "search", &key, &list, ttl);
                Ok(Some(list))
            }
            Err(e) => match hit {
                Some((c, _)) if matches!(e, MetadataError::Offline | MetadataError::Timeout) => {
                    Ok(Some(c))
                }
                _ => Err(e),
            },
        }
    }

    fn fetch_cached(
        &self,
        svc: &Arc<dyn MetadataService>,
        kind: SearchKind,
        id: &str,
        network: bool,
    ) -> Result<Option<Metadata>, MetadataError> {
        let key = format!("{}:{id}", kind.key());
        let hit: Option<(Metadata, bool)> = self.cached(svc.id(), "meta", &key);
        if let Some((m, true)) = &hit {
            return Ok(Some(m.clone()));
        }
        if !network {
            return Ok(hit.map(|(m, _)| m));
        }
        match svc.fetch(kind, id) {
            Ok(m) => {
                self.store(svc.id(), "meta", &key, &m, META_TTL);
                Ok(Some(m))
            }
            Err(e) => match hit {
                Some((m, _)) if matches!(e, MetadataError::Offline | MetadataError::Timeout) => {
                    Ok(Some(m))
                }
                _ => Err(e),
            },
        }
    }

    fn episode_cached(
        &self,
        svc: &Arc<dyn MetadataService>,
        show: &str,
        season: u32,
        episode: u32,
        network: bool,
    ) -> Result<Option<EpisodeMeta>, MetadataError> {
        let key = format!("{show}:{season}:{episode}");
        let hit: Option<(EpisodeMeta, bool)> = self.cached(svc.id(), "episode", &key);
        if let Some((m, true)) = &hit {
            return Ok(Some(m.clone()));
        }
        if !network {
            return Ok(hit.map(|(m, _)| m));
        }
        match svc.episode(show, season, episode) {
            Ok(m) => {
                self.store(svc.id(), "episode", &key, &m, META_TTL);
                Ok(Some(m))
            }
            Err(e) => match hit {
                Some((m, _)) if matches!(e, MetadataError::Offline | MetadataError::Timeout) => {
                    Ok(Some(m))
                }
                _ => Err(e),
            },
        }
    }

    fn parsed_for(&self, item: &MediaItem) -> Parsed {
        let mut p = parse_release_name(&item.title);
        if item.year.is_some() {
            p.year = item.year;
        }
        p
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve(
        &self,
        mode: Mode,
        kind: SearchKind,
        key: &str,
        title: &str,
        year: Option<u16>,
        hint: Option<&super::release::IdHint>,
        network: bool,
    ) -> Result<Resolved, MetadataError> {
        match self.choice(key) {
            Some(Some(c)) => {
                let svc = (self.services)(&c.service).ok_or(MetadataError::NoKey)?;
                return Ok(Resolved::Match(svc, c.kind, c.id));
            }
            Some(None) => return Ok(Resolved::Declined),
            None => {}
        }
        let threshold = self.threshold();
        let mut all: Vec<(Candidate, u8)> = Vec::new();
        let mut last_err: Option<MetadataError> = None;
        let mut pending = false;
        let mut any_service = false;
        for sid in mode.services() {
            let Some(svc) = (self.services)(sid) else {
                continue;
            };
            any_service = true;
            if let Some(h) = hint {
                let direct = match h.service {
                    HintService::Tmdb => *sid == TMDB,
                    HintService::Tvdb => *sid == TVDB,
                    HintService::Imdb => false,
                };
                if direct {
                    return Ok(Resolved::Match(svc, kind, h.id.clone()));
                }
                if h.service == HintService::Imdb && network {
                    match svc.find_imdb(kind, &h.id) {
                        Ok(Some(c)) => return Ok(Resolved::Match(svc, kind, c.id)),
                        Ok(None) | Err(MetadataError::NotFound) => {}
                        Err(e) => last_err = Some(e),
                    }
                }
            }
            match self.search_cached(&svc, kind, title, year, network) {
                Ok(Some(list)) => {
                    let mut scored: Vec<(Candidate, u8)> = list
                        .into_iter()
                        .map(|c| {
                            let s = confidence(title, year, &c);
                            (c, s)
                        })
                        .collect();
                    scored.sort_by_key(|a| std::cmp::Reverse(a.1));
                    if let Some((best, score)) = scored.first()
                        && *score >= threshold
                    {
                        let rival = scored.iter().skip(1).any(|(c, s)| {
                            c.id != best.id && score.saturating_sub(*s) < AMBIGUITY_MARGIN
                        });
                        if !rival || year.is_some() && rival_year_differs(best, &scored, year) {
                            return Ok(Resolved::Match(svc, kind, best.id.clone()));
                        }
                    }
                    all.extend(scored);
                }
                Ok(None) => pending = true,
                Err(e) => last_err = Some(e),
            }
        }
        if !any_service {
            return Err(MetadataError::NoKey);
        }
        if pending && all.is_empty() {
            return Ok(Resolved::Pending);
        }
        if all.is_empty()
            && let Some(e) = last_err
        {
            return Err(e);
        }
        all.sort_by_key(|a| std::cmp::Reverse(a.1));
        all.truncate(10);
        Ok(Resolved::Unmatched(all))
    }

    pub fn enrich(
        &self,
        source: &str,
        item: &mut MediaItem,
        show: Option<&ShowRef>,
        network: bool,
    ) -> Outcome {
        let mode = self.mode(source);
        if mode == Mode::Off {
            return Outcome::Off;
        }
        let Some(kind) = search_kind(&item.kind) else {
            return Outcome::Skipped;
        };
        if !needs(item) || item.metadata_from.is_some() {
            return Outcome::Skipped;
        }
        let episode = item.kind == MediaKind::Episode;
        let parsed = self.parsed_for(item);
        let (key, title, year) = if episode {
            let Some(s) = show else {
                return Outcome::Skipped;
            };
            (s.key.clone(), s.title.clone(), s.year)
        } else {
            (item.id.to_string(), parsed.title.clone(), parsed.year)
        };
        let resolved = self.resolve(
            mode,
            kind,
            &key,
            &title,
            year,
            parsed.id_hint.as_ref(),
            network,
        );
        let (svc, skind, id) = match resolved {
            Ok(Resolved::Match(s, k, id)) => (s, k, id),
            Ok(Resolved::Declined) => return Outcome::Skipped,
            Ok(Resolved::Pending) => {
                self.queue(source, item, show);
                return Outcome::Pending;
            }
            Ok(Resolved::Unmatched(c)) => return Outcome::Unmatched { candidates: c },
            Err(e) => return Outcome::Failed(e),
        };
        if episode {
            let s = item.season_number.or(parsed.season);
            let e = item.episode_number.or(parsed.episode);
            let (Some(s), Some(e)) = (s, e) else {
                return Outcome::Skipped;
            };
            return match self.episode_cached(&svc, &id, s, e, network) {
                Ok(Some(m)) => {
                    apply_episode(item, &m, &svc);
                    Outcome::Filled {
                        service: svc.id().to_string(),
                        id,
                    }
                }
                Ok(None) => {
                    self.queue(source, item, show);
                    Outcome::Pending
                }
                Err(e) => Outcome::Failed(e),
            };
        }
        match self.fetch_cached(&svc, skind, &id, network) {
            Ok(Some(m)) => {
                apply(item, &m, &svc);
                Outcome::Filled {
                    service: svc.id().to_string(),
                    id,
                }
            }
            Ok(None) => {
                self.queue(source, item, show);
                Outcome::Pending
            }
            Err(e) => Outcome::Failed(e),
        }
    }

    pub fn candidates(
        &self,
        source: &str,
        item: &MediaItem,
        show: Option<&ShowRef>,
    ) -> Result<Vec<(Candidate, u8)>, MetadataError> {
        let mode = self.mode(source);
        let kind = search_kind(&item.kind).ok_or(MetadataError::NotFound)?;
        let parsed = self.parsed_for(item);
        let (title, year) = match show {
            Some(s) => (s.title.clone(), s.year),
            None => (parsed.title.clone(), parsed.year),
        };
        let mut out = Vec::new();
        let mut last: Option<MetadataError> = None;
        for sid in mode.services() {
            let Some(svc) = (self.services)(sid) else {
                continue;
            };
            match self.search_cached(&svc, kind, &title, year, true) {
                Ok(Some(list)) => {
                    out.extend(list.into_iter().map(|c| {
                        let s = confidence(&title, year, &c);
                        (c, s)
                    }));
                }
                Ok(None) => {}
                Err(e) => last = Some(e),
            }
        }
        if out.is_empty()
            && let Some(e) = last
        {
            return Err(e);
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.1));
        Ok(out)
    }

    pub fn programme(&self, source: &str, q: &ProgrammeQuery, network: bool) -> ProgrammeOutcome {
        let mode = self.mode(source);
        if mode == Mode::Off {
            return ProgrammeOutcome::Off;
        }
        let Some(kind) = kind_of(q) else {
            return ProgrammeOutcome::Skipped;
        };
        let search_kind = match kind {
            ProgrammeKind::Movie => SearchKind::Movie,
            ProgrammeKind::Series => SearchKind::Tv,
        };
        let title = clean_title(&q.title);
        let year = year_in(&q.title);
        if title.is_empty() {
            return ProgrammeOutcome::Skipped;
        }
        let key = cache_key(q);
        let (svc, skind, id) =
            match self.resolve(mode, search_kind, &key, &title, year, None, network) {
                Ok(Resolved::Match(s, k, id)) => (s, k, id),
                Ok(Resolved::Declined) | Ok(Resolved::Unmatched(_)) => {
                    return ProgrammeOutcome::NoMatch;
                }
                Ok(Resolved::Pending) => return ProgrammeOutcome::Pending,
                Err(e) => return ProgrammeOutcome::Failed(e),
            };
        let meta = match self.fetch_cached(&svc, skind, &id, network) {
            Ok(Some(m)) => m,
            Ok(None) => return ProgrammeOutcome::Pending,
            Err(e) => return ProgrammeOutcome::Failed(e),
        };
        let mut info = ProgrammeInfo {
            service: svc.name().to_string(),
            title: meta.title.clone(),
            overview: meta.overview.clone().filter(|s| !s.is_empty()),
            poster_url: meta.poster_url.clone(),
            backdrop_url: meta.backdrop_url.clone(),
            cast: meta.cast.clone(),
            genres: meta.genres.clone(),
            year: meta.year,
            ..ProgrammeInfo::default()
        };
        if kind == ProgrammeKind::Series
            && let Some((s, e)) =
                episode_marker(&q.title).or_else(|| episode_marker(&q.description))
        {
            info.season = Some(s);
            info.episode = Some(e);
            if let Ok(Some(ep)) = self.episode_cached(&svc, &id, s, e, network) {
                info.episode_title = ep.title;
                info.still_url = ep.still_url;
                if let Some(o) = ep.overview.filter(|o| !o.is_empty()) {
                    info.overview = Some(o);
                }
            }
        }
        ProgrammeOutcome::Found(Box::new(info))
    }

    pub fn run_job(&self, item: &mut MediaItem, source: &str, show: Option<&ShowRef>) -> Outcome {
        self.enrich(source, item, show, true)
    }

    pub fn clear_cache(&self) -> Result<(), String> {
        self.library.clear_metadata()
    }

    pub fn cache_bytes(&self) -> u64 {
        self.library.metadata_bytes()
    }
}

fn rival_year_differs(best: &Candidate, all: &[(Candidate, u8)], year: Option<u16>) -> bool {
    let Some(y) = year else { return false };
    best.year.is_some_and(|b| b.abs_diff(y) <= 1)
        && all
            .iter()
            .skip(1)
            .filter(|(c, _)| c.id != best.id)
            .all(|(c, _)| c.year.is_none_or(|cy| cy.abs_diff(y) > 1))
}

enum Resolved {
    Match(Arc<dyn MetadataService>, SearchKind, String),
    Declined,
    Pending,
    Unmatched(Vec<(Candidate, u8)>),
}

fn set_image(item: &mut MediaItem, kind: ImageKind, url: &Option<String>) {
    let Some(url) = url else { return };
    if item
        .artwork
        .iter()
        .any(|i| i.kind == kind && i.url.is_some())
    {
        return;
    }
    item.artwork
        .retain(|i| !(i.kind == kind && i.url.is_none()));
    let seed = fnv(&item.id.to_string()) ^ kind as u64;
    item.artwork.insert(
        0,
        Image {
            kind,
            url: Some(url.clone()),
            blurhash: None,
            accent: None,
            seed,
            size: None,
        },
    );
}

fn apply(item: &mut MediaItem, m: &Metadata, svc: &Arc<dyn MetadataService>) {
    if item.overview.is_none() {
        item.overview = m.overview.clone().filter(|s| !s.is_empty());
    }
    if item.year.is_none() {
        item.year = m.year;
    }
    if item.runtime_secs.is_none() {
        item.runtime_secs = m.runtime_secs;
    }
    if item.rating.is_none() {
        item.rating = m.rating;
    }
    if item.content_rating.is_none() {
        item.content_rating = m.content_rating.clone();
    }
    if item.language.is_none() {
        item.language = m.language.clone();
    }
    if item.genres.is_empty() {
        item.genres = m.genres.clone();
    }
    if item.cast.is_empty() {
        item.cast = m.cast.clone();
    }
    set_image(item, ImageKind::Poster, &m.poster_url);
    set_image(item, ImageKind::Backdrop, &m.backdrop_url);
    item.metadata_from = Some(svc.name().to_string());
}

fn apply_episode(item: &mut MediaItem, m: &EpisodeMeta, svc: &Arc<dyn MetadataService>) {
    if item.overview.is_none() {
        item.overview = m.overview.clone().filter(|s| !s.is_empty());
    }
    if item.runtime_secs.is_none() {
        item.runtime_secs = m.runtime_secs;
    }
    if item.rating.is_none() {
        item.rating = m.rating;
    }
    if let Some(t) = &m.title
        && (item.title.starts_with("Episode ") || item.title.is_empty())
    {
        item.title = t.clone();
    }
    set_image(item, ImageKind::Thumb, &m.still_url);
    item.metadata_from = Some(svc.name().to_string());
}
