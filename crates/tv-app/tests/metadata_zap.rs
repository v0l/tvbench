use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Event, KeyName, Mods};
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::metadata_runner::Options;
use tv_core::media::ImageKind;
use tv_core::metadata::enricher::{Enricher, Services, set_mode, system_clock};
use tv_core::metadata::worker::LogoSet;
use tv_core::metadata::*;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, GuideCache, GuideEntry, Kind, Service};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::status::FrontendStatus;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

struct FakeBackend;

impl TunerBackend for FakeBackend {
    fn kind(&self) -> &'static str {
        "fake"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 1)],
        })
    }
    fn open(&self, _: &Tune, _: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        Err(TunerError::Busy)
    }
    fn stream_url(&self, _: &Tune, _: &[u16]) -> String {
        "http://127.0.0.1:1/".into()
    }
    fn frontends(&self) -> Result<Vec<FrontendStatus>, TunerError> {
        Ok(vec![FrontendStatus {
            index: 0,
            name: "Fake".into(),
            system: Some(System::DvbS2),
            in_use: false,
            freq_khz: 0,
            reading: Reading::default(),
            has_reading: false,
        }])
    }
}

struct Recorder {
    calls: Mutex<Vec<String>>,
    searches: AtomicUsize,
}

impl MetadataService for Recorder {
    fn id(&self) -> &'static str {
        TMDB
    }
    fn name(&self) -> &'static str {
        "TMDB"
    }
    fn attribution(&self) -> &'static str {
        ""
    }
    fn search(
        &self,
        _: SearchKind,
        title: &str,
        year: Option<u16>,
    ) -> MetadataResult<Vec<Candidate>> {
        self.searches.fetch_add(1, Ordering::SeqCst);
        self.calls
            .lock()
            .unwrap()
            .push(format!("search {title} {year:?}"));
        Ok(vec![Candidate {
            service: TMDB.into(),
            id: title.replace(' ', "_"),
            kind: SearchKind::Tv,
            title: title.into(),
            year,
            overview: None,
            poster_url: None,
        }])
    }
    fn fetch(&self, _: SearchKind, id: &str) -> MetadataResult<Metadata> {
        self.calls.lock().unwrap().push(format!("fetch {id}"));
        Ok(Metadata {
            service: TMDB.into(),
            id: id.into(),
            title: id.replace('_', " "),
            overview: Some("A plot.".into()),
            ..Metadata::default()
        })
    }
    fn episode(&self, _: &str, _: u32, _: u32) -> MetadataResult<EpisodeMeta> {
        Ok(EpisodeMeta::default())
    }
    fn image(&self, url: &str, _: ImageKind) -> MetadataResult<Vec<u8>> {
        self.calls.lock().unwrap().push(format!("image {url}"));
        Ok(Vec::new())
    }
    fn test(&self) -> MetadataResult<String> {
        Ok("ok".into())
    }
}

#[derive(Default)]
struct Sink(Mutex<Vec<String>>);

impl tv_core::metadata::worker::ImageSink for Sink {
    fn has(&self, url: &str, _: ImageKind) -> bool {
        self.0.lock().unwrap().iter().any(|u| u == url)
    }
    fn store(&self, url: &str, _: ImageKind, _: &[u8]) -> Result<(), String> {
        self.0.lock().unwrap().push(url.to_string());
        Ok(())
    }
}

struct Logos;

impl LogoSet for Logos {
    fn url(&self, key: &str) -> Option<String> {
        Some(format!("https://logos.example/{key}.png"))
    }
}

fn service(key: &str, name: &str, number: u32, sid: u16) -> Service {
    Service {
        key: key.into(),
        name: name.into(),
        number,
        kind: Kind::Tv,
        scrambled: false,
        service_id: sid,
        tune: Some(Tune::satellite(
            10_847_000,
            tv_providers::tuner::Polarisation::Horizontal,
            23_000,
            true,
        )),
        pids: vec![0, 17, 18],
        url: Some(format!("http://10.0.0.2:8875/?src=1&freq=10847&pids={sid}")),
        provider: String::new(),
        bouquets: Vec::new(),
        lcn: None,
        hd: false,
    }
}

fn entry(sid: u16, now: i64, title: &str) -> GuideEntry {
    GuideEntry {
        service_id: sid,
        start: now - 600,
        end: now + 1800,
        title: title.into(),
        text: String::new(),
        genre: String::new(),
        rating: String::new(),
        crid_series: String::new(),
        crid_episode: String::new(),
        image_url: String::new(),
    }
}

struct Rig {
    app: App,
    rec: Arc<Recorder>,
    enricher: Enricher,
    _cfg: tempfile::TempDir,
}

fn rig(online: bool) -> Rig {
    let cfg = tempfile::tempdir().unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(cfg.path().to_path_buf()));
    let books = tempfile::tempdir().unwrap();
    book::set_dir(Some(books.path().to_path_buf()));
    std::mem::forget(books);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    ChannelBook {
        services: vec![
            service("a", "Channel A", 1, 100),
            service("b", "Channel B", 2, 101),
            service("c", "Channel C", 3, 102),
        ],
        ..ChannelBook::default()
    }
    .save(&book::path_for("sat"))
    .unwrap();
    GuideCache {
        fetched_at: now,
        entries: vec![
            entry(100, now, "Harbour Lights: S01E02"),
            entry(101, now, "Harbour Lights: S01E03"),
            entry(102, now, "Quiet Orchard: S02E01"),
        ],
    }
    .save(&book::guide_path_for("sat"))
    .unwrap();
    let mut r = Registry::new();
    r.add_instance(
        ProviderEntry {
            id: "sat".into(),
            kind: "tuner".into(),
            enabled: true,
            name: Some("Dish".into()),
            url: None,
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(Tuner::new("sat", "Dish", Arc::new(FakeBackend))),
    );
    let config = tv_core::store::config_store(cfg.path()).unwrap();
    let library = tv_core::store::library_store(cfg.path()).unwrap();
    let rec = Arc::new(Recorder {
        calls: Mutex::new(Vec::new()),
        searches: AtomicUsize::new(0),
    });
    let rr = rec.clone();
    let services: Services = Arc::new(move |_| Some(rr.clone() as Arc<dyn MetadataService>));
    let enricher = Enricher::new(config, library, services, system_clock());
    if online {
        set_mode(enricher.config(), "sat", Mode::Tmdb).unwrap();
    }
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.wait_loaded();
    a.start_metadata_with(
        enricher.clone(),
        Arc::new(Sink::default()),
        Options {
            power: Arc::new(tv_app::power_gate::NoPowerInfo),
            logos: Some(Arc::new(Logos)),
            fetcher: Some(Arc::new(|_| Ok(Vec::new()))),
        },
    );
    Rig {
        app: a,
        rec,
        enricher,
        _cfg: cfg,
    }
}

fn pump_until(a: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    tv_wait::until(what, || {
        a.step(1.0 / 60.0);
        done(a)
    });
}

fn idle(a: &mut App, ms: u64) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        a.step(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn page(a: &mut App, key: KeyName) {
    for down in [true, false] {
        a.input(Event::Key {
            key,
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
}

fn open_live(a: &mut App) {
    a.open_tab(tv_app::nav::Destination::Live.index());
    pump_until(a, "the channels and their guide", |a| {
        a.live_view().is_some_and(|v| {
            !v.loading && v.model.count() >= 3 && v.model.channels().iter().all(|c| c.guide_loaded)
        })
    });
}

#[test]
fn zapping_three_channels_that_share_a_title_asks_the_service_once_per_title() {
    let mut r = rig(true);
    open_live(&mut r.app);
    let rec = r.rec.clone();
    pump_until(&mut r.app, "five lookups to finish", |_| {
        let n = r.enricher.library().work_counts();
        n.total() >= 5 && n.open() == 0
    });
    let after_listing = rec.calls.lock().unwrap().clone();
    let searches: Vec<&String> = after_listing
        .iter()
        .filter(|c| c.starts_with("search"))
        .collect();
    assert_eq!(searches.len(), 2, "{after_listing:?}");
    assert!(
        searches
            .iter()
            .any(|c| c.starts_with("search Harbour Lights "))
    );
    assert!(
        searches
            .iter()
            .any(|c| c.starts_with("search Quiet Orchard "))
    );
    let fetches = after_listing
        .iter()
        .filter(|c| c.starts_with("fetch"))
        .count();
    assert_eq!(fetches, 2);

    r.app.press(Key::Select);
    r.app.start_playback_for_scene_wait();
    for _ in 0..3 {
        let before = r.app.fake_started().len();
        page(&mut r.app, KeyName::PageUp);
        pump_until(&mut r.app, "the zapped channel to start", |a| {
            a.fake_started().len() > before
        });
    }
    assert!(
        r.app.fake_started().len() >= 3,
        "{:?}",
        r.app.fake_started()
    );
    idle(&mut r.app, 2500);
    assert_eq!(
        rec.calls.lock().unwrap().clone(),
        after_listing,
        "zapping made the service be called again"
    );
    tv_app::config::override_config_dir_on_this_thread(None);
}

#[test]
fn nothing_is_requested_from_the_live_screen_while_online_metadata_is_off() {
    let mut r = rig(false);
    open_live(&mut r.app);
    idle(&mut r.app, 3000);
    r.app.press(Key::Select);
    r.app.start_playback_for_scene_wait();
    page(&mut r.app, KeyName::PageUp);
    idle(&mut r.app, 1500);
    assert!(r.rec.calls.lock().unwrap().is_empty());
    assert_eq!(r.enricher.library().work_counts().total(), 0);
    tv_app::config::override_config_dir_on_this_thread(None);
}
