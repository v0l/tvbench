use std::sync::Arc;
use std::time::Duration;

use tv_core::demo::Demo;
use tv_core::media::{MediaId, MediaItem, MediaKind};
use tv_core::playback::{
    ChapterInfo, QualityOptions, Segment, SessionState, StreamInfo, TrackList, Trickplay,
};
use tv_core::provider::{Ctx, Details, Provider, ProviderError, ProviderResult};
use tv_core::registry::{BadgedItem, Config, MemoryCredentials, MergedRow, Registry};

use crate::config::config_dir;
use crate::jobs::{Job, Reporter};

pub fn base_registry() -> Registry {
    let mut r = Registry::new();
    r.register_type(
        tv_core::sources::built_in_spec("demo", "Demo library"),
        Arc::new(|c: &tv_core::registry::BuildContext<'_>| {
            Ok(Arc::new(Demo::with_id(&c.entry.id)) as Arc<dyn Provider>)
        }),
    );
    r.register_type(
        tv_core::sources::built_in_spec(tv_core::demo::STRESS_TYPE, "Stress library"),
        Arc::new(|c: &tv_core::registry::BuildContext<'_>| {
            Ok(Arc::new(Demo::stress_with_id(&c.entry.id)) as Arc<dyn Provider>)
        }),
    );
    tv_providers::register_all(&mut r);
    r
}

pub fn stress_registry() -> Registry {
    let mut r = base_registry();
    let cfg =
        Config::parse("[[provider]]\nid='demo'\ntype='stress'\nname='Stress library'\n").unwrap();
    r.build(&cfg, &MemoryCredentials::default());
    r
}

pub fn default_registry() -> Registry {
    let mut r = base_registry();
    let cfg = Config::parse("[[provider]]\nid='demo'\ntype='demo'\nname='Demo library'\n").unwrap();
    r.build(&cfg, &MemoryCredentials::default());
    r
}

pub fn locale_tag() -> String {
    let raw = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    let base = raw.split(['.', '@']).next().unwrap_or("");
    if base.len() >= 5 && base.as_bytes()[2] == b'_' {
        base.replace('_', "-")
    } else {
        "en-US".to_string()
    }
}

pub fn metadata_enricher(dir: &std::path::Path) -> Option<tv_core::metadata::enricher::Enricher> {
    let config = tv_core::store::config_store(dir).ok()?;
    let library = tv_core::store::library_store(dir).ok()?;
    Some(tv_providers::metadata_glue::enricher(
        config,
        library,
        &locale_tag(),
    ))
}

pub fn attach_metadata(r: &mut Registry, dir: &std::path::Path) {
    if let Some(e) = metadata_enricher(dir) {
        r.set_wrapper(Arc::new(move |p| {
            tv_core::metadata::wrapper::Enriched::wrap(p, e.clone())
        }));
    }
}

pub fn registry_from_config_dir() -> (Registry, Vec<(String, ProviderError)>) {
    let dir = config_dir();
    let mut r = base_registry();
    attach_metadata(&mut r, &dir);
    let cfg = match tv_core::sources::manage::load(&dir) {
        Ok(c) => c,
        Err(e) => {
            return (
                r,
                vec![(
                    tv_core::sources::manage::FILE.to_string(),
                    ProviderError::Other(e),
                )],
            );
        }
    };
    let creds = tv_core::store::credentials_at(&dir);
    let failures = r.build(&cfg, &*creds);
    (r, failures)
}

#[derive(Clone, Debug)]
pub enum RowState {
    Loading,
    Ready(Vec<BadgedItem>),
    Failed(ProviderError),
}

#[derive(Clone, Debug, Default)]
pub struct SearchOutcome {
    pub hits: Vec<BadgedItem>,
    pub suggestion: Option<String>,
}

#[derive(Clone, Debug)]
pub struct HomeRow {
    pub merged: MergedRow,
    pub state: RowState,
}

pub type RowJob = Job<RowState>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionPhase {
    Started,
    Progress,
    Stopped,
}

pub type PlayStart = Result<(MediaItem, tv_core::media::Stream, Option<StreamInfo>), String>;

#[derive(Clone, Debug, Default)]
pub struct Preplay {
    pub info: Option<StreamInfo>,
    pub can_transcode: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Extras {
    pub quality: Option<QualityOptions>,
    pub segments: Vec<Segment>,
    pub trickplay: Option<Trickplay>,
    pub chapters: Vec<ChapterInfo>,
    pub tracks: Option<TrackList>,
    pub next: Option<MediaItem>,
}

#[derive(Clone, Debug)]
pub struct LiveEntry {
    pub item: MediaItem,
    pub number: Option<String>,
    pub guide: Vec<tv_core::media::Programme>,
    pub tuned_to: Option<String>,
    pub radio: bool,
    pub offset_minutes: Option<i32>,
    pub lcn: Option<u32>,
    pub bouquets: Vec<String>,
    pub hd: bool,
}

#[derive(Clone)]
pub struct Data {
    pub registry: Registry,
    pub timeout: Duration,
    pub failures: Vec<(String, ProviderError)>,
    pub reporter: Arc<Reporter>,
}

impl Data {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            timeout: Duration::from_secs(15),
            failures: Vec::new(),
            reporter: Arc::new(Reporter::new()),
        }
    }

    pub fn merged_rows_job(&self) -> Job<Vec<MergedRow>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            d.reporter.flush();
            pollster::block_on(d.registry.merged_rows(&ctx))
        })
    }

    pub fn report(&self, id: &MediaId, position_secs: u32, finished: bool) {
        let d = self.clone();
        let id = id.clone();
        self.reporter.run(move || {
            let _ = d.report_blocking(&id, position_secs, finished);
        });
    }

    pub fn set_watched(&self, id: &MediaId, watched: bool) {
        let d = self.clone();
        let id = id.clone();
        self.reporter.run(move || {
            let mut ctx = Ctx::new(0);
            ctx.timeout = d.timeout;
            if let Some(p) = d.registry.get(&id.provider)
                && let Some(pr) = p.progress()
            {
                let _ = pollster::block_on(pr.set_watched(&ctx, &id, watched));
            }
        });
    }

    pub fn set_favourite(&self, id: &MediaId, favourite: bool) {
        let d = self.clone();
        let id = id.clone();
        self.reporter.run(move || {
            let mut ctx = Ctx::new(0);
            ctx.timeout = d.timeout;
            if let Some(p) = d.registry.get(&id.provider)
                && let Some(pr) = p.progress()
            {
                let _ = pollster::block_on(pr.set_favourite(&ctx, &id, favourite));
            }
        });
    }

    pub fn row_job(&self, merged: MergedRow) -> RowJob {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            match pollster::block_on(d.registry.row_items(&ctx, &merged, 40)) {
                Ok(v) => RowState::Ready(v),
                Err(e) => RowState::Failed(e),
            }
        })
    }

    pub fn diagnose_job(&self) -> Job<Vec<(String, ProviderError)>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            pollster::block_on(d.registry.diagnose(&ctx))
        })
    }

    pub fn details_job(&self, id: MediaId) -> Job<Result<Details, String>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            d.reporter.flush();
            d.details_blocking(&ctx, &id).map_err(|e| e.to_string())
        })
    }

    pub fn guide_job(&self, id: MediaId) -> Job<Vec<tv_core::media::Programme>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            let Some(p) = d.registry.get(&id.provider) else {
                return Vec::new();
            };
            let Some(l) = p.live() else {
                return Vec::new();
            };
            pollster::block_on(l.guide(&ctx, &id)).unwrap_or_default()
        })
    }

    pub fn playing_guide_job(
        &self,
        id: MediaId,
    ) -> Job<(Vec<tv_core::media::Programme>, Option<i32>)> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            let Some(p) = d.registry.get(&id.provider) else {
                return (Vec::new(), None);
            };
            let Some(l) = p.live() else {
                return (Vec::new(), None);
            };
            let guide = pollster::block_on(l.guide(&ctx, &id)).unwrap_or_default();
            (guide, l.clock_offset_minutes())
        })
    }

    pub fn programme_job(
        &self,
        source: String,
        query: tv_core::metadata::programme::ProgrammeQuery,
    ) -> Job<tv_core::metadata::enricher::ProgrammeOutcome> {
        let dir = crate::config::config_dir();
        Job::spawn(
            Duration::from_secs(30),
            move |_ctx| match metadata_enricher(&dir) {
                Some(e) => e.programme(&source, &query, true),
                None => tv_core::metadata::enricher::ProgrammeOutcome::Off,
            },
        )
    }

    pub fn logos_job(&self, wanted: Vec<(MediaId, String)>) -> Job<Vec<(MediaId, String)>> {
        let dir = crate::config::config_dir();
        Job::spawn(Duration::from_secs(60), move |_ctx| {
            let (Ok(config), Ok(library)) = (
                tv_core::store::config_store(&dir),
                tv_core::store::library_store(&dir),
            ) else {
                return Vec::new();
            };
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let mut providers: Vec<String> =
                wanted.iter().map(|(i, _)| i.provider.clone()).collect();
            providers.sort();
            providers.dedup();
            let mut out = Vec::new();
            for provider in providers {
                let (ids, names): (Vec<MediaId>, Vec<String>) = wanted
                    .iter()
                    .filter(|(i, _)| i.provider == provider)
                    .cloned()
                    .unzip();
                let urls = tv_providers::logos::logo_urls(
                    &config,
                    &library,
                    &provider,
                    &names,
                    now,
                    &tv_providers::logos::fetch_logo_text,
                );
                out.extend(
                    ids.into_iter()
                        .zip(urls)
                        .filter_map(|(i, u)| u.map(|u| (i, u))),
                );
            }
            out
        })
    }

    pub fn channels_job(&self) -> Job<Vec<LiveEntry>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| d.lineup_blocking(&ctx, true))
    }

    pub fn lineup_job(&self) -> Job<Vec<LiveEntry>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| d.lineup_blocking(&ctx, false))
    }

    fn lineup_blocking(&self, ctx: &Ctx, with_guide: bool) -> Vec<LiveEntry> {
        let mut out = Vec::new();
        for p in self.registry.providers() {
            let Some(l) = p.live() else { continue };
            let Ok(chs) = pollster::block_on(l.channels(ctx)) else {
                continue;
            };
            let offset_minutes = l.clock_offset_minutes();
            let ids: Vec<MediaId> = chs.iter().map(|c| c.item.id.clone()).collect();
            let mut guides: std::collections::HashMap<MediaId, Vec<tv_core::media::Programme>> =
                if with_guide {
                    pollster::block_on(l.guides(ctx, &ids))
                        .unwrap_or_default()
                        .into_iter()
                        .collect()
                } else {
                    Default::default()
                };
            for c in chs {
                let guide = guides.remove(&c.item.id).unwrap_or_default();
                out.push(LiveEntry {
                    item: c.item,
                    number: c.number,
                    guide,
                    tuned_to: c.tuned_to,
                    radio: c.radio,
                    offset_minutes,
                    lcn: c.lcn,
                    bouquets: c.bouquets,
                    hd: c.hd,
                });
            }
        }
        out
    }

    pub fn guides_job(
        &self,
        ids: Vec<MediaId>,
    ) -> Job<Vec<(MediaId, Vec<tv_core::media::Programme>)>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            let mut out = Vec::new();
            let mut by_provider: Vec<(String, Vec<MediaId>)> = Vec::new();
            for id in ids {
                match by_provider.iter_mut().find(|(p, _)| *p == id.provider) {
                    Some((_, v)) => v.push(id),
                    None => by_provider.push((id.provider.clone(), vec![id])),
                }
            }
            for (provider, ids) in by_provider {
                let Some(p) = d.registry.get(&provider) else {
                    continue;
                };
                let Some(l) = p.live() else { continue };
                if let Ok(got) = pollster::block_on(l.guides(&ctx, &ids)) {
                    out.extend(got);
                }
            }
            out
        })
    }

    pub fn refresh_guide_job(&self, ids: Vec<MediaId>) -> Job<Result<String, String>> {
        let d = self.clone();
        Job::spawn(Duration::from_secs(900), move |ctx| {
            let mut notes = Vec::new();
            let mut by_provider: Vec<(String, Vec<MediaId>)> = Vec::new();
            for id in ids {
                match by_provider.iter_mut().find(|(p, _)| *p == id.provider) {
                    Some((_, v)) => v.push(id),
                    None => by_provider.push((id.provider.clone(), vec![id])),
                }
            }
            for (provider, ids) in by_provider {
                let Some(p) = d.registry.get(&provider) else {
                    continue;
                };
                let Some(l) = p.live() else { continue };
                match pollster::block_on(l.refresh_guide(&ctx, &ids)) {
                    Ok(n) => notes.push(n),
                    Err(ProviderError::Unsupported) => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
            Ok(notes.join(", "))
        })
    }

    pub fn guide_step_job(
        &self,
        first: Vec<MediaId>,
    ) -> Job<Result<Option<tv_core::provider::GuideProgress>, String>> {
        let d = self.clone();
        Job::spawn(Duration::from_secs(120), move |ctx| {
            let mut sum: Option<tv_core::provider::GuideProgress> = None;
            for p in d.registry.providers() {
                let Some(l) = p.live() else { continue };
                match pollster::block_on(l.background_guide_step(&ctx, &first)) {
                    Ok(g) => {
                        sum = Some(match sum {
                            None => g,
                            Some(s) => tv_core::provider::GuideProgress {
                                done: s.done + g.done,
                                total: s.total + g.total,
                                complete: s.complete && g.complete,
                                last_complete: match (s.last_complete, g.last_complete) {
                                    (Some(a), Some(b)) => Some(a.min(b)),
                                    _ => None,
                                },
                                events_read: s.events_read + g.events_read,
                                next_services: [s.next_services, g.next_services].concat(),
                            },
                        });
                    }
                    Err(ProviderError::Unsupported) => {}
                    Err(ProviderError::Cancelled) => return Ok(sum),
                    Err(e) => return Err(e.to_string()),
                }
            }
            Ok(sum)
        })
    }

    pub fn now_next_job(&self, id: MediaId) -> Job<Result<usize, String>> {
        let d = self.clone();
        Job::spawn(Duration::from_secs(30), move |ctx| {
            let Some(p) = d.registry.get(&id.provider) else {
                return Ok(0);
            };
            let Some(l) = p.live() else { return Ok(0) };
            match pollster::block_on(l.now_next_here(&ctx, &id)) {
                Ok(n) => Ok(n),
                Err(ProviderError::Unsupported) => Ok(0),
                Err(e) => Err(e.to_string()),
            }
        })
    }

    pub fn set_channel_favourite(&self, id: &MediaId, favourite: bool) {
        let d = self.clone();
        let id = id.clone();
        self.reporter.run(move || {
            let mut ctx = Ctx::new(0);
            ctx.timeout = d.timeout;
            if let Some(p) = d.registry.get(&id.provider)
                && let Some(l) = p.live()
            {
                let _ = pollster::block_on(l.set_channel_favourite(&ctx, &id, favourite));
            }
        });
    }

    pub fn signal_job(&self, id: MediaId) -> Job<Option<tv_core::media::SignalReading>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            let p = d.registry.get(&id.provider)?;
            pollster::block_on(p.signal(&ctx, &id)).ok().flatten()
        })
    }

    pub fn frontends_job(&self) -> Job<Vec<(String, Vec<tv_core::media::FrontendRow>)>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            let mut out = Vec::new();
            for e in d.registry.entries() {
                let Some(p) = d.registry.get(&e.id) else {
                    continue;
                };
                let rows = pollster::block_on(p.frontends(&ctx)).unwrap_or_default();
                if !rows.is_empty() {
                    out.push((p.display_name().to_string(), rows));
                }
            }
            out
        })
    }

    pub fn search_job(&self, q: String) -> Job<SearchOutcome> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            if q.trim().is_empty() {
                return SearchOutcome::default();
            }
            let hits = pollster::block_on(d.registry.search(&ctx, &q, 40));
            let suggestion = if hits.is_empty() {
                pollster::block_on(d.registry.suggest(&ctx, &q))
            } else {
                None
            };
            SearchOutcome { hits, suggestion }
        })
    }

    pub fn library_job(&self, lib: crate::view_library::Library) -> Job<Vec<(MediaItem, String)>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            crate::view_library::load_blocking(&d, &ctx, lib)
        })
    }

    pub fn health_job(&self, id: String) -> Job<bool> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            d.registry
                .get(&id)
                .map(|p| pollster::block_on(p.health(&ctx)).is_ok())
                .unwrap_or(false)
        })
    }

    pub fn source_state_job(
        &self,
        id: String,
    ) -> Job<(crate::view_settings::SourceState, Option<ProviderError>)> {
        use crate::view_settings::SourceState;
        use tv_core::provider::AuthState;
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            let Some(p) = d.registry.get(&id) else {
                return (SourceState::Unreachable, None);
            };
            if let Err(e) = pollster::block_on(p.health(&ctx)) {
                return (SourceState::Unreachable, Some(e));
            }
            match p.auth_state() {
                AuthState::SignedOut | AuthState::Expired => (SourceState::SignedOut, None),
                _ => (SourceState::Connected, None),
            }
        })
    }

    pub fn extras_job(&self, id: MediaId) -> Job<Extras> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| d.extras_blocking(&ctx, &id))
    }

    pub fn extras_blocking(&self, ctx: &Ctx, id: &MediaId) -> Extras {
        let mut out = Extras::default();
        let Some(p) = self.registry.get(&id.provider) else {
            return out;
        };
        if let Some(q) = p.quality() {
            out.quality = pollster::block_on(q.quality(ctx, id)).ok();
        }
        if let Some(s) = p.segments() {
            out.segments = pollster::block_on(s.segments(ctx, id)).unwrap_or_default();
        }
        if let Some(t) = p.trickplay() {
            out.trickplay = pollster::block_on(t.trickplay(ctx, id)).ok().flatten();
        }
        if let Some(c) = p.chapters() {
            out.chapters = pollster::block_on(c.chapters(ctx, id)).unwrap_or_default();
        }
        if let Some(t) = p.tracks() {
            out.tracks = pollster::block_on(t.tracks(ctx, id)).ok();
        }
        if let Ok(d) = self.details_blocking(ctx, id) {
            out.next = self.next_episode_blocking(ctx, &d.item);
        }
        out
    }

    pub fn next_episode_blocking(&self, ctx: &Ctx, item: &MediaItem) -> Option<MediaItem> {
        if item.kind != MediaKind::Episode {
            return None;
        }
        let season = item.parent.clone()?;
        let season_details = self.details_blocking(ctx, &season).ok()?;
        let kids = season_details.children;
        let at = kids.iter().position(|k| k.id == item.id)?;
        if let Some(n) = kids.get(at + 1) {
            return Some(n.clone());
        }
        let show = season_details.item.parent?;
        let seasons = self.details_blocking(ctx, &show).ok()?.children;
        let si = seasons.iter().position(|s| s.id == season)?;
        let next_season = seasons.get(si + 1)?;
        self.details_blocking(ctx, &next_season.id)
            .ok()?
            .children
            .into_iter()
            .next()
    }

    pub fn play_report_job(&self, id: MediaId) -> Job<tv_core::playback::PlayReport> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            let Some(p) = d.registry.get(&id.provider) else {
                return tv_core::playback::PlayReport::unknown();
            };
            pollster::block_on(p.play_report(&ctx, &id)).unwrap_or_default()
        })
    }

    pub fn stream_with_job(
        &self,
        id: MediaId,
        option: String,
        start_secs: u32,
    ) -> Job<Result<(tv_core::media::Stream, StreamInfo), String>> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            let p = d
                .registry
                .get(&id.provider)
                .ok_or_else(|| ProviderError::NotFound.to_string())?;
            let q = p
                .quality()
                .ok_or_else(|| ProviderError::Unsupported.to_string())?;
            pollster::block_on(q.stream_with(&ctx, &id, &option, start_secs))
                .map_err(|e| e.to_string())
        })
    }

    pub fn session_event(&self, id: &MediaId, phase: SessionPhase, secs: f64, paused: bool) {
        let d = self.clone();
        let id = id.clone();
        self.reporter.run(move || {
            let mut ctx = Ctx::new(0);
            ctx.timeout = d.timeout;
            let Some(p) = d.registry.get(&id.provider) else {
                return;
            };
            let Some(s) = p.play_session() else { return };
            let state = SessionState {
                position_secs: secs,
                paused,
            };
            let _ = match phase {
                SessionPhase::Started => pollster::block_on(s.started(&ctx, &id, state)),
                SessionPhase::Progress => pollster::block_on(s.progressed(&ctx, &id, state)),
                SessionPhase::Stopped => pollster::block_on(s.stopped(&ctx, &id, state)),
            };
        });
    }

    pub fn play_job(&self, id: MediaId) -> Job<PlayStart> {
        self.play_job_with(id, None)
    }

    pub fn preplay_job(&self, id: MediaId) -> Job<Preplay> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            let Some(p) = d.registry.get(&id.provider) else {
                return Preplay::default();
            };
            let Some(q) = p.quality() else {
                return Preplay::default();
            };
            match pollster::block_on(q.quality(&ctx, &id)) {
                Ok(o) => Preplay {
                    info: Some(o.current),
                    can_transcode: o.can_transcode,
                },
                Err(_) => Preplay::default(),
            }
        })
    }

    pub fn transcode_allowed(&self, provider: &str) -> bool {
        self.registry
            .entries()
            .iter()
            .find(|e| e.id == provider)
            .and_then(|e| e.options.get("allow_transcode"))
            .is_some_and(|v| v == "true")
    }

    pub fn play_job_with(&self, id: MediaId, option: Option<String>) -> Job<PlayStart> {
        let d = self.clone();
        Job::spawn(self.timeout, move |ctx| {
            d.reporter.flush();
            let item = d
                .details_blocking(&ctx, &id)
                .map_err(|e| e.to_string())?
                .item;
            if let Some(option) = option {
                let p = d
                    .registry
                    .get(&id.provider)
                    .ok_or_else(|| ProviderError::NotFound.to_string())?;
                let q = p
                    .quality()
                    .ok_or_else(|| ProviderError::Unsupported.to_string())?;
                let start = item.resume_secs.unwrap_or(0);
                let (stream, info) = pollster::block_on(q.stream_with(&ctx, &id, &option, start))
                    .map_err(|e| e.to_string())?;
                return Ok((item, stream, Some(info)));
            }
            let stream = d
                .first_stream_blocking(&ctx, &id)
                .map_err(|e| e.to_string())
                .inspect_err(|e| log::warn!("resolve on {} failed: {e}", id.provider))?;
            log::info!(
                "resolved a stream on {} at {}",
                id.provider,
                tv_core::redact::place(&stream.url)
            );
            Ok((item, stream, None))
        })
    }

    pub fn home_rows_blocking(&self, ctx: &Ctx) -> Vec<HomeRow> {
        let merged = pollster::block_on(self.registry.merged_rows(ctx));
        merged
            .into_iter()
            .map(|m| {
                let state = match pollster::block_on(self.registry.row_items(ctx, &m, 40)) {
                    Ok(v) => RowState::Ready(v),
                    Err(e) => RowState::Failed(e),
                };
                HomeRow { merged: m, state }
            })
            .collect()
    }

    pub fn details_blocking(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        let p = self
            .registry
            .get(&id.provider)
            .ok_or(ProviderError::NotFound)?;
        let d = p.details().ok_or(ProviderError::Unsupported)?;
        pollster::block_on(d.details(ctx, id))
    }

    pub fn first_stream_blocking(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<tv_core::media::Stream> {
        let p = self
            .registry
            .get(&id.provider)
            .ok_or(ProviderError::NotFound)?;
        let pl = p.playable().ok_or(ProviderError::Unsupported)?;
        pollster::block_on(pl.streams(ctx, id))?
            .into_iter()
            .next()
            .ok_or(ProviderError::NotFound)
    }

    pub fn report_blocking(
        &self,
        id: &MediaId,
        position_secs: u32,
        finished: bool,
    ) -> ProviderResult<()> {
        let mut ctx = Ctx::new(0);
        ctx.timeout = self.timeout;
        let p = self
            .registry
            .get(&id.provider)
            .ok_or(ProviderError::NotFound)?;
        let pr = p.progress().ok_or(ProviderError::Unsupported)?;
        pollster::block_on(pr.report(
            &ctx,
            id,
            tv_core::provider::ProgressReport {
                position_secs,
                finished,
            },
        ))
    }
}

pub fn first_children_playable(children: &[MediaItem]) -> Option<&MediaItem> {
    children
        .iter()
        .find(|c| !c.watched && c.kind.is_playable())
        .or_else(|| children.iter().find(|c| c.kind.is_playable()))
}
