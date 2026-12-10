use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use tv_core::media::{ImageKind, MediaItem};
use tv_core::metadata::enricher::Enricher;
use tv_core::metadata::worker::{Conditions, Gate, ImageSink, Status, Tick, Worker};
use tv_store::work::{PRIORITY_BROWSED, PRIORITY_SWEEP, PRIORITY_VISIBLE};

use crate::images::{DiskCache, ImageSource};
use crate::textures::{BACKDROP_SIZE, POSTER_SIZE, STILL_SIZE};

pub const CACHE_CAP: u64 = 256 << 20;
pub const IDLE_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default)]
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
        DiskImages {
            cache: DiskCache::new(dir, CACHE_CAP),
        }
    }

    fn sizes(kind: ImageKind) -> &'static [(u32, u32)] {
        match kind {
            ImageKind::Poster => &[POSTER_SIZE],
            ImageKind::Backdrop => &[BACKDROP_SIZE, STILL_SIZE],
            ImageKind::Thumb => &[STILL_SIZE],
            ImageKind::Logo => &[(256, 128)],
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

#[derive(Default)]
pub struct Flags {
    playing: AtomicBool,
    offline: AtomicBool,
}

impl Conditions for Flags {
    fn playing(&self) -> bool {
        self.playing.load(Ordering::SeqCst)
    }
    fn network_up(&self) -> bool {
        !self.offline.load(Ordering::SeqCst)
    }
}

struct Shared {
    status: Mutex<WorkerView>,
    stop: AtomicBool,
    wake: (Mutex<bool>, Condvar),
}

pub struct Offer {
    pub items: Vec<MediaItem>,
    pub priority: i64,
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
        let flags = Arc::new(Flags::default());
        let shared = Arc::new(Shared {
            status: Mutex::new(WorkerView::default()),
            stop: AtomicBool::new(false),
            wake: (Mutex::new(false), Condvar::new()),
        });
        let (offers, rx) = channel::<Offer>();
        let changes = enricher.library().subscribe_changes();
        let mut worker = Worker::new(&enricher, flags.clone(), images);
        let _ = enricher.library().work_release_leases(0);
        let t_shared = shared.clone();
        let t_enricher = enricher.clone();
        let thread = std::thread::Builder::new()
            .name("metadata-worker".into())
            .spawn(move || {
                let mut last_worked = std::time::Instant::now() - Duration::from_secs(60);
                loop {
                    if t_shared.stop.load(Ordering::SeqCst) {
                        return;
                    }
                    while let Ok(o) = rx.try_recv() {
                        let mut by_source: std::collections::BTreeMap<String, Vec<MediaItem>> =
                            std::collections::BTreeMap::new();
                        for item in o.items {
                            by_source.entry(item.id.provider.clone()).or_default().push(item);
                        }
                        for (source, items) in by_source {
                            t_enricher.queue_items(&source, &items, o.priority);
                        }
                    }
                    let tick = worker.tick();
                    if tick == Tick::Worked {
                        last_worked = std::time::Instant::now();
                    }
                    let mut view = WorkerView {
                        active: tick == Tick::Worked || last_worked.elapsed() < Duration::from_millis(600),
                        gate: Some(worker.gate()),
                        status: Some(worker.status()),
                    };
                    if let Some(s) = &mut view.status {
                        s.current = worker.current();
                    }
                    *t_shared.status.lock().unwrap_or_else(|e| e.into_inner()) = view;
                    crate::wake::notify();
                    if tick == Tick::Worked {
                        continue;
                    }
                    let (lock, cv) = &t_shared.wake;
                    let mut go = lock.lock().unwrap_or_else(|e| e.into_inner());
                    if !*go {
                        go = cv
                            .wait_timeout(go, IDLE_WAIT)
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

    pub fn set_playing(&self, playing: bool) {
        self.flags.playing.store(playing, Ordering::SeqCst);
    }

    pub fn set_online(&self, online: bool) {
        let was_offline = self.flags.offline.swap(!online, Ordering::SeqCst);
        if was_offline && online {
            self.nudge();
        }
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

    fn offer(&self, items: Vec<MediaItem>, priority: i64) {
        if items.is_empty() {
            return;
        }
        let _ = self.offers.send(Offer { items, priority });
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

impl Drop for MetadataRunner {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.nudge();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
