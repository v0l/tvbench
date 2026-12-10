use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tv_core::media::*;
use tv_core::provider::*;
use tv_core::registry::{BuildContext, Registry};

use super::background;
use super::book::{ChannelBook, GuideCache, Kind, Service, guide_path_for, path_for};
use super::claim::{Claim, claim_for};
use super::{TunerBackend, TunerError};
use crate::paging::paged;

pub fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

const YIELD_WAIT: Duration = Duration::from_millis(
    super::guide::READ_SLICE_MS + super::satip::DEFAULT_TIMEOUT_SECS * 1000,
);
const PAUSED_FOR_PLAY: &str = "Guide paused while a channel starts";

type XmltvGuide = HashMap<String, Vec<(i64, i64, String)>>;

pub struct Tuner {
    id: String,
    name: String,
    backend: Arc<dyn TunerBackend>,
    book_path: std::path::PathBuf,
    guide_path: std::path::PathBuf,
    xmltv: Option<String>,
    guide_wait: Duration,
    background_dwell: Duration,
    now_next_dwell: Duration,
    lineup: Mutex<Option<Vec<Service>>>,
    claim: Arc<Claim>,
}

impl Tuner {
    pub fn new(id: &str, name: &str, backend: Arc<dyn TunerBackend>) -> Tuner {
        Tuner {
            id: id.to_string(),
            name: name.to_string(),
            backend,
            book_path: path_for(id),
            guide_path: guide_path_for(id),
            xmltv: None,
            guide_wait: Duration::from_secs(40),
            background_dwell: background::DWELL,
            now_next_dwell: background::NOW_NEXT_DWELL,
            lineup: Mutex::new(None),
            claim: claim_for(id),
        }
    }

    pub fn with_guide_wait(mut self, wait: Duration) -> Tuner {
        self.guide_wait = wait;
        self
    }

    pub fn with_dwells(mut self, background: Duration, now_next: Duration) -> Tuner {
        self.background_dwell = background;
        self.now_next_dwell = now_next;
        self
    }

    pub fn with_paths(mut self, book: std::path::PathBuf, guide: std::path::PathBuf) -> Tuner {
        self.book_path = book;
        self.guide_path = guide;
        self
    }

    pub fn with_xmltv(mut self, source: Option<String>) -> Tuner {
        self.xmltv = source;
        self
    }

    fn services(&self, ctx: &Ctx) -> ProviderResult<Vec<Service>> {
        ctx.cancel.check()?;
        let book = ChannelBook::load(&self.book_path);
        if !book.services.is_empty() {
            return Ok(book.services);
        }
        if let Some(l) = self.lineup.lock().unwrap().clone() {
            return Ok(l);
        }
        match self.backend.lineup() {
            Ok(Some(l)) => {
                *self.lineup.lock().unwrap() = Some(l.clone());
                Ok(l)
            }
            Ok(None) => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }

    fn remember_offset(&self, offset: Option<i32>) {
        let Some(m) = offset else { return };
        let mut book = ChannelBook::load(&self.book_path);
        if book.tot_offset_minutes != Some(m) {
            book.tot_offset_minutes = Some(m);
            if let Err(e) = book.save(&self.book_path) {
                log::warn!("channel book offset not saved: {e}");
            }
        }
    }

    fn item(&self, s: &Service) -> MediaItem {
        let mut m = MediaItem::new(MediaId::new(&self.id, &s.key), MediaKind::Channel, &s.name);
        m.subtitle = Some(match s.reason() {
            Some(_) => format!("Channel {}, encrypted", s.number),
            None if s.kind == Kind::Radio => format!("Radio {}", s.number),
            None => format!("Channel {}", s.number),
        });
        m.overview = s.reason().map(str::to_string);
        m.live = true;
        m.artwork = vec![Image {
            kind: ImageKind::Poster,
            url: None,
            blurhash: None,
            accent: None,
            seed: fnv(&s.key),
            size: None,
        }];
        m
    }

    fn find(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Service> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        self.services(ctx)?
            .into_iter()
            .find(|s| s.key == id.id)
            .ok_or(ProviderError::NotFound)
    }

    fn xmltv_for(&self, service: &Service) -> Option<Vec<(i64, i64, String)>> {
        let all = self.xmltv_all()?;
        Self::pick(&all, service)
    }

    fn pick(
        all: &XmltvGuide,
        service: &Service,
    ) -> Option<Vec<(i64, i64, String)>> {
        let sid = service.service_id.to_string();
        all.get(&service.key)
            .or_else(|| all.get(&sid))
            .or_else(|| all.get(&service.name))
            .filter(|v| !v.is_empty())
            .cloned()
    }

    fn xmltv_all(&self) -> Option<XmltvGuide> {
        let source = self.xmltv.as_ref()?;
        let text = if source.starts_with("http://") || source.starts_with("https://") {
            let mut r = crate::http::agent().get(source).call().ok()?;
            r.body_mut()
                .with_config()
                .limit(crate::iptv::GUIDE_CAP)
                .read_to_string()
                .ok()?
        } else {
            std::fs::read_to_string(source).ok()?
        };
        Some(crate::iptv::parse_xmltv(&text))
    }

    fn frontends_refuse(&self, freq_khz: u32) -> bool {
        self.backend
            .frontends()
            .is_ok_and(|rows| super::status::no_free_frontend(&rows, freq_khz))
    }

    fn without_xmltv(&self, services: Vec<Service>) -> Vec<Service> {
        let Some(all) = self.xmltv_all() else {
            return services;
        };
        services
            .into_iter()
            .filter(|s| Self::pick(&all, s).is_none())
            .collect()
    }
}

#[async_trait]
impl Provider for Tuner {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        &self.name
    }

    fn icon(&self) -> &str {
        "live"
    }

    fn capabilities(&self) -> Vec<Capability> {
        vec![
            Capability::Browse,
            Capability::Search,
            Capability::Details,
            Capability::Playable,
            Capability::Live,
        ]
    }

    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        ctx.cancel.check()?;
        self.backend.describe().map_err(ProviderError::from)?;
        Ok(Health::Ok)
    }

    async fn signal(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Option<SignalReading>> {
        let s = self.find(ctx, id)?;
        let Some(t) = s.tune.as_ref() else {
            return Ok(None);
        };
        let rows = self.backend.frontends().map_err(ProviderError::from)?;
        Ok(rows
            .iter()
            .find(|f| f.in_use && f.freq_khz / 1000 == t.freq_khz / 1000)
            .or_else(|| rows.iter().find(|f| f.in_use))
            .filter(|f| f.has_reading)
            .map(|f| SignalReading {
                locked: f.reading.locked,
                strength: f.reading.strength,
                quality: f.reading.quality,
            }))
    }

    async fn frontends(&self, ctx: &Ctx) -> ProviderResult<Vec<FrontendRow>> {
        ctx.cancel.check()?;
        let rows = self.backend.frontends().map_err(ProviderError::from)?;
        Ok(rows
            .into_iter()
            .map(|f| FrontendRow {
                index: f.index,
                name: f.name.clone(),
                kind: f.system.map(|s| s.label().to_string()).unwrap_or_default(),
                in_use: f.in_use,
                freq_mhz: f.freq_khz / 1000,
                reading: SignalReading {
                    locked: f.reading.locked,
                    strength: f.reading.strength,
                    quality: f.reading.quality,
                },
            })
            .collect())
    }

    fn browse(&self) -> Option<&dyn Browse> {
        Some(self)
    }
    fn search(&self) -> Option<&dyn Search> {
        Some(self)
    }
    fn details(&self) -> Option<&dyn DetailsCap> {
        Some(self)
    }
    fn playable(&self) -> Option<&dyn Playable> {
        Some(self)
    }
    fn live(&self) -> Option<&dyn Live> {
        Some(self)
    }
}

#[async_trait]
impl Browse for Tuner {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        ctx.cancel.check()?;
        Ok(vec![Section {
            id: "live".into(),
            title: "Live TV".into(),
            kind: MediaKind::Channel,
        }])
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        if section != "live" {
            return Err(ProviderError::NotFound);
        }
        paged(
            self.services(ctx)?.iter().map(|s| self.item(s)).collect(),
            &page,
        )
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        ctx.cancel.check()?;
        Ok(vec![HomeRow {
            id: "live".into(),
            title: "Live TV".into(),
            role: RowRole::Collection,
            kind: MediaKind::Channel,
        }])
    }

    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        self.section_items(ctx, row, page).await
    }
}

#[async_trait]
impl Search for Tuner {
    async fn search(
        &self,
        ctx: &Ctx,
        query: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let q = query.trim();
        if q.is_empty() {
            return paged(Vec::new(), &page);
        }
        let hits = tv_core::text_match::rank(q, self.services(ctx)?, |s| s.name.as_str(), |_| &[])
            .iter()
            .map(|s| self.item(s))
            .collect();
        paged(hits, &page)
    }

    async fn names(&self, ctx: &Ctx) -> Vec<String> {
        self.services(ctx)
            .map(|v| v.into_iter().map(|s| s.name).collect())
            .unwrap_or_default()
    }
}

#[async_trait]
impl DetailsCap for Tuner {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        let s = self.find(ctx, id)?;
        Ok(Details {
            item: self.item(&s),
            children: Vec::new(),
            similar: Vec::new(),
        })
    }
}

#[async_trait]
impl Playable for Tuner {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        let s = self.find(ctx, id)?;
        if let Some(reason) = s.reason() {
            return Err(ProviderError::Other(reason.into()));
        }
        let _turn = self.claim.take_for_play(YIELD_WAIT);
        if let Some(t) = s.tune.as_ref()
            && self.frontends_refuse(t.freq_khz)
        {
            return Err(ProviderError::Other(super::status::NO_FREE_FRONTEND.into()));
        }
        let url = self
            .backend
            .channel_url(&s)
            .ok_or_else(|| ProviderError::Other("This channel has no tuning data".into()))?;
        Ok(vec![Stream {
            url,
            headers: Vec::new(),
            container: Some("mpegts".into()),
            audio: Vec::new(),
            subtitles: Vec::new(),
            chapters: Vec::new(),
            resume_secs: 0,
            live: true,
            audio_only: s.kind == Kind::Radio,
            colour: None,
        }])
    }
}

#[async_trait]
impl Live for Tuner {
    async fn channels(&self, ctx: &Ctx) -> ProviderResult<Vec<Channel>> {
        let favourites = ChannelBook::load(&self.book_path).favourites;
        Ok(self
            .services(ctx)?
            .iter()
            .map(|s| {
                let mut item = self.item(s);
                item.favourite = favourites.contains(&s.key);
                Channel {
                    item,
                    number: Some(s.number.to_string()),
                    tuned_to: s.tune.as_ref().map(|t| t.describe()),
                    radio: s.kind == Kind::Radio,
                    lcn: s.lcn,
                    bouquets: s.bouquets.clone(),
                    hd: s.hd,
                }
            })
            .collect())
    }

    async fn guides(
        &self,
        ctx: &Ctx,
        channels: &[MediaId],
    ) -> ProviderResult<Vec<(MediaId, Vec<Programme>)>> {
        if self.xmltv.is_some() {
            let mut out = Vec::new();
            for c in channels {
                ctx.cancel.check()?;
                out.push((c.clone(), self.guide(ctx, c).await.unwrap_or_default()));
            }
            return Ok(out);
        }
        let services = self.services(ctx)?;
        let cache = GuideCache::load(&self.guide_path);
        let mut by_sid: HashMap<u16, Vec<&super::book::GuideEntry>> = HashMap::new();
        for e in &cache.entries {
            by_sid.entry(e.service_id).or_default().push(e);
        }
        Ok(channels
            .iter()
            .map(|id| {
                let list = services
                    .iter()
                    .find(|s| s.key == id.id && id.provider == self.id)
                    .and_then(|s| by_sid.get(&s.service_id))
                    .map(|v| {
                        v.iter()
                            .map(|e| {
                                let mut p = Programme::new(
                                    id.clone(),
                                    e.title.clone(),
                                    e.start,
                                    e.end,
                                );
                                p.description = e.text.clone();
                                p.genre = e.genre.clone();
                p.rating = e.rating.clone();
                p.crid_series = e.crid_series.clone();
                p.crid_episode = e.crid_episode.clone();
                                p
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                (id.clone(), list)
            })
            .collect())
    }

    async fn refresh_guide(&self, ctx: &Ctx, first: &[MediaId]) -> ProviderResult<String> {
        let services = self.services(ctx)?;
        let mut wanted: Vec<super::Tune> = Vec::new();
        for id in first {
            let Some(t) = services
                .iter()
                .find(|s| s.key == id.id && id.provider == self.id)
                .and_then(|s| s.tune.as_ref())
            else {
                continue;
            };
            if !wanted
                .iter()
                .any(|x| x.freq_khz == t.freq_khz && x.pol == t.pol)
            {
                wanted.push(t.clone());
            }
        }
        if wanted.is_empty() {
            return Ok("No channels to read the guide for".into());
        }
        let Some(_hold) = self.claim.background() else {
            return Err(ProviderError::Other(PAUSED_FOR_PLAY.into()));
        };
        if let Ok(rows) = self.backend.frontends()
            && wanted
                .iter()
                .all(|t| super::status::no_free_frontend(&rows, t.freq_khz))
        {
            return Err(ProviderError::Other(super::status::NO_FREE_FRONTEND.into()));
        }
        let mut total = 0;
        for t in &wanted {
            ctx.cancel.check()?;
            if self.claim.yield_requested() {
                return Err(ProviderError::Other(PAUSED_FOR_PLAY.into()));
            }
            let mut builder = super::guide::GuideBuilder::new(&["eng"]);
            let cancel = ctx.cancel.clone();
            let claim = self.claim.clone();
            match super::guide::listen_until(
                &*self.backend,
                t,
                self.guide_wait,
                &mut builder,
                &move || cancel.is_cancelled() || claim.yield_requested(),
            ) {
                Ok(()) => {}
                Err(super::TunerError::Busy) => {
                    return Err(ProviderError::Other(super::status::NO_FREE_FRONTEND.into()));
                }
                Err(_) => continue,
            }
            total += builder.len();
            let now = builder.utc_now.unwrap_or(0);
            let mut cache = GuideCache::load(&self.guide_path);
            cache.merge(builder.finish(), now);
            cache.save(&self.guide_path).map_err(ProviderError::Other)?;
        }
        Ok(format!("{total} programmes read from the air"))
    }

    async fn set_channel_favourite(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        favourite: bool,
    ) -> ProviderResult<()> {
        let s = self.find(ctx, id)?;
        let mut book = ChannelBook::load(&self.book_path);
        if book.services.is_empty() {
            return Err(ProviderError::Unsupported);
        }
        book.favourites.retain(|k| *k != s.key);
        if favourite {
            book.favourites.push(s.key);
        }
        book.save(&self.book_path).map_err(ProviderError::Other)
    }

    async fn background_guide_step(
        &self,
        ctx: &Ctx,
        first: &[MediaId],
    ) -> ProviderResult<GuideProgress> {
        ctx.cancel.check()?;
        let book = ChannelBook::load(&self.book_path);
        let services = self.services(ctx)?;
        let service_transponders: Vec<(String, String)> = services
            .iter()
            .filter_map(|s| {
                s.tune
                    .as_ref()
                    .map(|t| (background::transponder_key(t), s.key.clone()))
            })
            .collect();
        let state_path = background::state_path_for(&self.guide_path);
        let mut state = background::GuideState::load(&state_path);
        let now = background::unix_now();
        let first_keys: Vec<String> = first
            .iter()
            .filter(|i| i.provider == self.id)
            .map(|i| i.id.clone())
            .collect();
        let order = background::visit_order(
            &self.without_xmltv(services),
            &book.favourites,
            &state.watched,
            &first_keys,
        );
        let total = order.len();
        let progress = |state: &background::GuideState, read: usize| {
            let complete = state.visited.is_empty() && state.last_complete.is_some();
            GuideProgress {
                done: if complete {
                    total
                } else {
                    order
                        .iter()
                        .filter(|v| state.visited.contains(&v.key))
                        .count()
                },
                total,
                complete,
                last_complete: state.last_complete,
                events_read: read,
                next_services: order
                    .iter()
                    .find(|v| !state.visited.contains(&v.key))
                    .map(|next| {
                        service_transponders
                            .iter()
                            .filter(|(k, _)| *k == next.key)
                            .map(|(_, s)| s.clone())
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        };
        if total == 0 {
            return Ok(progress(&state, 0));
        }
        if state.fresh(now) {
            return Ok(progress(&state, 0));
        }
        let Some(next) = order.iter().find(|v| !state.visited.contains(&v.key)) else {
            state.visited.clear();
            state.last_complete = Some(now);
            state.save(&state_path).map_err(ProviderError::Other)?;
            return Ok(progress(&state, 0));
        };
        let Some(_hold) = self.claim.background() else {
            return Err(ProviderError::Other(PAUSED_FOR_PLAY.into()));
        };
        if self.frontends_refuse(next.tune.freq_khz) {
            return Err(ProviderError::Other(super::status::NO_FREE_FRONTEND.into()));
        }
        let mut builder = super::guide::GuideBuilder::new(&["eng"]);
        let cancel = ctx.cancel.clone();
        let claim = self.claim.clone();
        match super::guide::listen_until(
            &*self.backend,
            &next.tune,
            self.background_dwell,
            &mut builder,
            &move || cancel.is_cancelled() || claim.yield_requested(),
        ) {
            Ok(()) => {}
            Err(super::TunerError::Busy) => {
                return Err(ProviderError::Other(super::status::NO_FREE_FRONTEND.into()));
            }
            Err(_) => {}
        }
        let read = builder.len();
        let utc = builder.utc_now.unwrap_or(now);
        self.remember_offset(builder.offset_minutes);
        let mut cache = GuideCache::load(&self.guide_path);
        cache.merge(builder.finish(), utc);
        cache.save(&self.guide_path).map_err(ProviderError::Other)?;
        if ctx.cancel.is_cancelled() || self.claim.yield_requested() {
            return Err(ProviderError::Cancelled);
        }
        state.visited.push(next.key.clone());
        if order.iter().all(|v| state.visited.contains(&v.key)) {
            state.visited.clear();
            state.last_complete = Some(now);
        }
        state.save(&state_path).map_err(ProviderError::Other)?;
        Ok(progress(&state, read))
    }

    fn clock_offset_minutes(&self) -> Option<i32> {
        ChannelBook::load(&self.book_path).tot_offset_minutes
    }

    async fn now_next_here(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<usize> {
        let s = self.find(ctx, id)?;
        let Some(t) = s.tune.as_ref() else {
            return Ok(0);
        };
        let state_path = background::state_path_for(&self.guide_path);
        let mut state = background::GuideState::load(&state_path);
        state.note_watched(&s.key);
        if let Err(e) = state.save(&state_path) {
            log::warn!("guide state not saved: {e}");
        }
        let Some(_hold) = self.claim.background_after_play(YIELD_WAIT) else {
            return Ok(0);
        };
        let mut builder = super::guide::GuideBuilder::new(&["eng"]);
        let cancel = ctx.cancel.clone();
        let claim = self.claim.clone();
        super::guide::listen_until(
            &*self.backend,
            t,
            self.now_next_dwell,
            &mut builder,
            &move || cancel.is_cancelled() || claim.yield_requested(),
        )
        .map_err(ProviderError::from)?;
        let read = builder.len();
        let utc = builder.utc_now.unwrap_or_else(background::unix_now);
        self.remember_offset(builder.offset_minutes);
        let mut cache = GuideCache::load(&self.guide_path);
        cache.merge(builder.finish(), utc);
        cache.save(&self.guide_path).map_err(ProviderError::Other)?;
        Ok(read)
    }

    async fn guide(&self, ctx: &Ctx, channel: &MediaId) -> ProviderResult<Vec<Programme>> {
        let s = self.find(ctx, channel)?;
        if let Some(x) = self.xmltv_for(&s) {
            return Ok(x
                .into_iter()
                .map(|(start, stop, title)| Programme::new(channel.clone(), title, start, stop))
                .collect());
        }
        let cache = GuideCache::load(&self.guide_path);
        Ok(cache
            .entries
            .iter()
            .filter(|e| e.service_id == s.service_id)
            .map(|e| {
                let mut p = Programme::new(channel.clone(), e.title.clone(), e.start, e.end);
                p.description = e.text.clone();
                p.genre = e.genre.clone();
                p.rating = e.rating.clone();
                p.crid_series = e.crid_series.clone();
                p.crid_episode = e.crid_episode.clone();
                p
            })
            .collect())
    }
}

pub fn build_backend(
    kind: &str,
    url: &str,
    options: &std::collections::BTreeMap<String, String>,
) -> Result<Arc<dyn TunerBackend>, TunerError> {
    let timeout = Duration::from_secs(5);
    match kind {
        "hdhomerun" => Ok(Arc::new(
            super::hdhomerun::HdHomeRun::new(url).with_timeout(timeout),
        )),
        #[cfg(target_os = "linux")]
        "dvb" => {
            let adapter = options
                .get("adapter")
                .and_then(|a| a.parse().ok())
                .unwrap_or(0);
            Ok(Arc::new(super::dvb::LocalDvb::open(adapter)?))
        }
        _ => {
            let mut s = super::satip::SatIp::from_address(url)?.with_timeout(timeout);
            if let Some(src) = options.get("source").and_then(|s| s.parse::<u8>().ok()) {
                s = s.with_source(src);
            }
            Ok(Arc::new(s))
        }
    }
}

pub fn register(r: &mut Registry) {
    r.register_type(
        crate::specs::tuner_spec(),
        Arc::new(|c: &BuildContext<'_>| {
            let e = c.entry;
            let kind = e
                .options
                .get("backend")
                .map(String::as_str)
                .unwrap_or("satip");
            let url = e.url.clone().unwrap_or_default();
            if url.is_empty() && kind != "dvb" {
                return Err(ProviderError::Other("A tuner needs an address".into()));
            }
            let backend = build_backend(kind, &url, &e.options).map_err(ProviderError::from)?;
            let name = e.name.clone().unwrap_or_else(|| "Tuner".into());
            Ok(
                Arc::new(Tuner::new(&e.id, &name, backend).with_xmltv(e.path.clone()))
                    as Arc<dyn Provider>,
            )
        }),
    );
}
