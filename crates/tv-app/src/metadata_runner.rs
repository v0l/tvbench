use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use tv_core::channel_logo::LogoIndex;
use tv_core::media::{ImageKind, MediaItem};
use tv_core::metadata::enricher::Enricher;
use tv_core::metadata::programme::ProgrammeQuery;
use tv_core::metadata::worker::{Conditions, Gate, ImageSink, LogoSet, Status, Tick, Worker};
use tv_core::metadata::{MetadataError, MetadataResult};
use tv_core::retry::{Backoff, Outcome};
use tv_store::work::{PRIORITY_BROWSED, PRIORITY_DETAILS, PRIORITY_SWEEP, PRIORITY_VISIBLE};

use crate::images::{DiskCache, ImageSource};
use crate::power_gate::{Cached, NoPowerInfo, PowerSource};
use crate::textures::{BACKDROP_SIZE, POSTER_SIZE, STILL_SIZE};

pub const CACHE_CAP: u64 = 256 << 20;
pub const IDLE_WAIT: Duration = Duration::from_secs(2);

pub fn wait_after(
    tick: &Tick,
    backoff: &mut Backoff,
    now: Duration,
    frame: Duration,
) -> Option<Duration> {
    match tick {
        Tick::Worked => None,
        Tick::Gated(_) | Tick::Idle { .. } => Some(backoff.rearm(Outcome::Empty, now, frame)),
    }
}
pub const LOGO_SIZE: (u32, u32) = (96, 96);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkerView {
    pub active: bool,
    pub gate: Option<Gate>,
    pub status: Option<Status>,
}

impl WorkerView {
    pub fn chip(&self) -> Option<&'static str> {
        self.active.then_some("Fetching details")
    }
}

pub struct DiskImages {
    cache: DiskCache,
}

impl DiskImages {
    pub fn new(dir: std::path::PathBuf) -> DiskImages {
        DiskImages::with_cap(dir, CACHE_CAP)
    }

    pub fn with_cap(dir: std::path::PathBuf, cap: u64) -> DiskImages {
        DiskImages {
            cache: DiskCache::new(dir, cap),
        }
    }

    pub fn cache(&self) -> &DiskCache {
        &self.cache
    }

    fn sizes(kind: ImageKind) -> &'static [(u32, u32)] {
        match kind {
            ImageKind::Poster => &[POSTER_SIZE],
            ImageKind::Backdrop => &[BACKDROP_SIZE, STILL_SIZE],
            ImageKind::Thumb => &[STILL_SIZE],
            ImageKind::Logo => &[LOGO_SIZE],
        }
    }
}

impl ImageSink for DiskImages {
    fn has(&self, url: &str, kind: ImageKind) -> bool {
        Self::sizes(kind).iter().all(|(w, h)| {
            let key = ImageSource::Url(url.to_string()).cache_key(*w, *h);
            self.cache.get(&key).is_some()
        })
    }

    fn store(&self, url: &str, kind: ImageKind, bytes: &[u8]) -> Result<(), String> {
        for (w, h) in Self::sizes(kind) {
            let key = ImageSource::Url(url.to_string()).cache_key(*w, *h);
            let d = crate::images::decode_and_fit(bytes, *w, *h)?;
            self.cache.put(&key, &d);
        }
        Ok(())
    }
}

pub struct Flags {
    playing: AtomicBool,
    offline: AtomicBool,
    power: Arc<dyn PowerSource>,
}

impl Flags {
    pub fn new(power: Arc<dyn PowerSource>) -> Flags {
        Flags {
            playing: AtomicBool::new(false),
            offline: AtomicBool::new(false),
            power,
        }
    }
}

impl Conditions for Flags {
    fn playing(&self) -> bool {
        self.playing.load(Ordering::SeqCst)
    }
    fn network_up(&self) -> bool {
        !self.offline.load(Ordering::SeqCst)
    }
    fn metered(&self) -> bool {
        self.power.metered()
    }
    fn on_battery(&self) -> bool {
        self.power.on_battery()
    }
}

pub struct IndexedLogos {
    index: Mutex<LogoIndex>,
}

impl IndexedLogos {
    pub fn new(index: LogoIndex) -> IndexedLogos {
        IndexedLogos {
            index: Mutex::new(index),
        }
    }
}

impl LogoSet for IndexedLogos {
    fn url(&self, channel_key: &str) -> Option<String> {
        let idx = self.index.lock().unwrap_or_else(|e| e.into_inner());
        idx.find(channel_key).map(tv_providers::logos::logo_url)
    }
}

pub struct LazyLogos {
    library: tv_store::LibraryStore,
    clock: tv_core::metadata::enricher::Clock,
    index: Mutex<Option<LogoIndex>>,
}

impl LazyLogos {
    pub fn new(
        library: tv_store::LibraryStore,
        clock: tv_core::metadata::enricher::Clock,
    ) -> LazyLogos {
        LazyLogos {
            library,
            clock,
            index: Mutex::new(None),
        }
    }
}

impl LogoSet for LazyLogos {
    fn url(&self, channel_key: &str) -> Option<String> {
        let mut g = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let idx = g.get_or_insert_with(|| {
            tv_providers::logos::load_index(
                &self.library,
                (self.clock)(),
                &tv_providers::logos::fetch_logo_text,
            )
        });
        idx.find(channel_key).map(tv_providers::logos::logo_url)
    }
}

pub type Fetcher = Arc<dyn Fn(&str) -> MetadataResult<Vec<u8>> + Send + Sync>;

pub fn http_fetcher() -> Fetcher {
    Arc::new(|url: &str| tv_providers::logos::fetch_bytes(url).map_err(|_| MetadataError::Offline))
}

struct Shared {
    status: Mutex<WorkerView>,
    stop: AtomicBool,
    frame_us: AtomicU64,
    wake: (Mutex<bool>, Condvar),
}

pub enum Offer {
    Items {
        items: Vec<MediaItem>,
        priority: i64,
    },
    Programmes {
        source: String,
        queries: Vec<ProgrammeQuery>,
        priority: i64,
    },
    Logos {
        source: String,
        names: Vec<String>,
    },
}

pub struct Options {
    pub power: Arc<dyn PowerSource>,
    pub logos: Option<Arc<dyn LogoSet>>,
    pub fetcher: Option<Fetcher>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            power: Arc::new(NoPowerInfo),
            logos: None,
            fetcher: None,
        }
    }
}

impl Options {
    pub fn system() -> Options {
        Options {
            power: Arc::new(Cached::new(crate::power_gate::SystemPower::new())),
            logos: None,
            fetcher: Some(http_fetcher()),
        }
    }
}

pub struct MetadataRunner {
    enricher: Enricher,
    shared: Arc<Shared>,
    flags: Arc<Flags>,
    offers: Sender<Offer>,
    changes: Receiver<String>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl MetadataRunner {
    pub fn start(enricher: Enricher, images: Arc<dyn ImageSink>) -> MetadataRunner {
        let mut options = Options::system();
        options.logos = Some(Arc::new(LazyLogos::new(
            enricher.library().clone(),
            enricher.clock(),
        )));
        MetadataRunner::start_with(enricher, images, options)
    }

    pub fn start_with(
        enricher: Enricher,
        images: Arc<dyn ImageSink>,
        options: Options,
    ) -> MetadataRunner {
        let flags = Arc::new(Flags::new(options.power));
        let shared = Arc::new(Shared {
            status: Mutex::new(WorkerView::default()),
            stop: AtomicBool::new(false),
            frame_us: AtomicU64::new(16_667),
            wake: (Mutex::new(false), Condvar::new()),
        });
        let (offers, rx) = channel::<Offer>();
        let changes = enricher.library().subscribe_changes();
        let mut worker = Worker::new(&enricher, flags.clone(), images);
        if let Some(l) = options.logos {
            worker = worker.with_logos(l);
        }
        if let Some(f) = options.fetcher {
            worker = worker.with_fetcher(f);
        }
        let _ = enricher.library().work_release_leases(0);
        let t_shared = shared.clone();
        let t_enricher = enricher.clone();
        let thread = std::thread::Builder::new()
            .name("metadata-worker".into())
            .spawn(move || {
                let mut last_worked = std::time::Instant::now() - Duration::from_secs(60);
                let mut backoff = Backoff::new(IDLE_WAIT).with_idle(IDLE_WAIT);
                let epoch = std::time::Instant::now();
                loop {
                    if t_shared.stop.load(Ordering::SeqCst) {
                        return;
                    }
                    while let Ok(o) = rx.try_recv() {
                        apply_offer(&t_enricher, o);
                    }
                    let tick = worker.tick();
                    if tick == Tick::Worked {
                        last_worked = std::time::Instant::now();
                    }
                    let mut view = WorkerView {
                        active: tick == Tick::Worked
                            || last_worked.elapsed() < Duration::from_millis(600),
                        gate: Some(worker.gate()),
                        status: Some(worker.status()),
                    };
                    if let Some(s) = &mut view.status {
                        s.current = worker.current();
                    }
                    let changed = {
                        let mut shown = t_shared.status.lock().unwrap_or_else(|e| e.into_inner());
                        let changed = *shown != view;
                        *shown = view;
                        changed
                    };
                    if changed {
                        crate::wake::notify();
                    }
                    if tick == Tick::Worked {
                        continue;
                    }
                    let frame = Duration::from_micros(t_shared.frame_us.load(Ordering::Relaxed));
                    let wait =
                        wait_after(&tick, &mut backoff, epoch.elapsed(), frame).unwrap_or_default();
                    let (lock, cv) = &t_shared.wake;
                    let mut go = lock.lock().unwrap_or_else(|e| e.into_inner());
                    if !*go {
                        go = cv
                            .wait_timeout(go, wait)
                            .unwrap_or_else(|e| e.into_inner())
                            .0;
                    }
                    *go = false;
                }
            })
            .ok();
        MetadataRunner {
            enricher,
            shared,
            flags,
            offers,
            changes,
            thread,
        }
    }

    pub fn enricher(&self) -> &Enricher {
        &self.enricher
    }

    pub fn view(&self) -> WorkerView {
        self.shared
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn nudge(&self) {
        let (lock, cv) = &self.shared.wake;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cv.notify_all();
    }

    pub fn set_frame(&self, frame: Duration) {
        self.shared
            .frame_us
            .store(frame.as_micros().max(1) as u64, Ordering::Relaxed);
    }

    pub fn set_playing(&self, playing: bool) {
        self.flags.playing.store(playing, Ordering::SeqCst);
    }

    pub fn set_online(&self, online: bool) {
        let was_offline = self.flags.offline.swap(!online, Ordering::SeqCst);
        if was_offline && online {
            self.nudge();
        }
    }

    pub fn offer_details(&self, item: MediaItem) {
        self.offer(vec![item], PRIORITY_DETAILS);
    }

    pub fn offer_visible(&self, items: Vec<MediaItem>) {
        self.offer(items, PRIORITY_VISIBLE);
    }

    pub fn offer_browsed(&self, items: Vec<MediaItem>) {
        self.offer(items, PRIORITY_BROWSED);
    }

    pub fn offer_sweep(&self, items: Vec<MediaItem>) {
        self.offer(items, PRIORITY_SWEEP);
    }

    pub fn offer_programmes(&self, source: &str, queries: Vec<ProgrammeQuery>, priority: i64) {
        if queries.is_empty() {
            return;
        }
        let _ = self.offers.send(Offer::Programmes {
            source: source.to_string(),
            queries,
            priority,
        });
        self.nudge();
    }

    pub fn offer_logos(&self, source: &str, names: Vec<String>) {
        if names.is_empty() {
            return;
        }
        let _ = self.offers.send(Offer::Logos {
            source: source.to_string(),
            names,
        });
        self.nudge();
    }

    fn offer(&self, items: Vec<MediaItem>, priority: i64) {
        if items.is_empty() {
            return;
        }
        let _ = self.offers.send(Offer::Items { items, priority });
        self.nudge();
    }

    pub fn drain_changes(&self, max: usize) -> Vec<String> {
        let mut out = Vec::new();
        while out.len() < max {
            match self.changes.try_recv() {
                Ok(k) => out.push(k),
                Err(_) => break,
            }
        }
        out
    }
}

fn apply_offer(e: &Enricher, o: Offer) {
    match o {
        Offer::Items { items, priority } => {
            let mut by_source: std::collections::BTreeMap<String, Vec<MediaItem>> =
                std::collections::BTreeMap::new();
            for item in items {
                by_source
                    .entry(item.id.provider.clone())
                    .or_default()
                    .push(item);
            }
            for (source, items) in by_source {
                e.queue_items(&source, &items, priority);
            }
        }
        Offer::Programmes {
            source,
            queries,
            priority,
        } => {
            for q in &queries {
                e.queue_programme(&source, q, priority);
            }
        }
        Offer::Logos { source, names } => {
            e.queue_logos(&source, &names);
        }
    }
}

impl Drop for MetadataRunner {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.nudge();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
