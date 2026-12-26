use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::data::{Data, base_registry};
use tv_core::media::ImageKind;
use tv_core::metadata::enricher::{Enricher, Services, system_clock};
use tv_core::metadata::worker::NoImages;
use tv_core::metadata::*;
use tv_core::registry::{Config, MemoryCredentials, ProviderEntry};

struct Recorder {
    calls: Mutex<Vec<String>>,
    delay: Duration,
    count: AtomicUsize,
}

impl Recorder {
    fn new(delay: Duration) -> Arc<Recorder> {
        Arc::new(Recorder {
            calls: Mutex::new(Vec::new()),
            delay,
            count: AtomicUsize::new(0),
        })
    }

    fn log(&self, s: String) {
        self.count.fetch_add(1, Ordering::SeqCst);
        self.calls.lock().unwrap().push(s);
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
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
        self.log(format!("search {title} {year:?}"));
        Ok(vec![Candidate {
            service: TMDB.into(),
            id: title.replace(' ', "_"),
            kind: SearchKind::Movie,
            title: title.into(),
            year,
            overview: None,
            poster_url: None,
        }])
    }
    fn fetch(&self, _: SearchKind, id: &str) -> MetadataResult<Metadata> {
        self.log(format!("fetch {id}"));
        Ok(Metadata {
            service: TMDB.into(),
            id: id.into(),
            title: id.replace('_', " "),
            overview: Some(format!("Plot of {id}")),
            ..Metadata::default()
        })
    }
    fn episode(&self, _: &str, _: u32, _: u32) -> MetadataResult<EpisodeMeta> {
        Ok(EpisodeMeta::default())
    }
    fn image(&self, _: &str, _: ImageKind) -> MetadataResult<Vec<u8>> {
        Ok(Vec::new())
    }
    fn test(&self) -> MetadataResult<String> {
        Ok("ok".into())
    }
}

fn media_dir(tag: &str, n: usize) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-worker-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    for i in 0..n {
        let name = format!("Quiet Harbour {i:03} (2020)");
        std::fs::create_dir_all(d.join(&name)).unwrap();
        std::fs::write(d.join(&name).join(format!("{name}.mp4")), "x").unwrap();
    }
    d
}

fn enricher_for(dir: &Path, rec: Arc<Recorder>) -> Enricher {
    let config = tv_core::store::config_store(dir).unwrap();
    let library = tv_core::store::library_store(dir).unwrap();
    let services: Services = Arc::new(move |_| Some(rec.clone() as Arc<dyn MetadataService>));
    Enricher::new(config, library, services, system_clock())
}

fn build_app(dir: &Path, media: &Path, enricher: &Enricher) -> App {
    tv_app::config::override_config_dir_on_this_thread(Some(dir.to_path_buf()));
    let mut r = base_registry();
    let lf = tv_providers::local_folder::LocalFolder::open(
        "folder",
        "Films",
        media,
        media.join(".state.json"),
    );
    let entry = ProviderEntry {
        id: "folder".into(),
        kind: "local_folder".into(),
        enabled: true,
        name: Some("Films".into()),
        url: None,
        path: Some(media.display().to_string()),
        credentials: None,
        options: Default::default(),
    };
    let _ = Config::parse("").map(|_| MemoryCredentials::default());
    r.add_instance(
        entry,
        tv_core::metadata::wrapper::Enriched::wrap(Arc::new(lf), enricher.clone()),
    );
    let mut app = App::with_data(Data::new(r));
    app.start_metadata_with(
        enricher.clone(),
        Arc::new(NoImages),
        tv_app::metadata_runner::Options::default(),
    );
    app.wait_loaded();
    app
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

fn filled(a: &App) -> usize {
    a.library_overviews().iter().filter(|o| o.is_some()).count()
}

#[test]
fn nothing_is_requested_while_every_source_is_off() {
    let cfg = tempfile::tempdir().unwrap();
    let media = media_dir("off", 3);
    let rec = Recorder::new(Duration::ZERO);
    let enricher = enricher_for(cfg.path(), rec.clone());
    let mut app = build_app(cfg.path(), &media, &enricher);
    app.open_tab(tv_app::nav::Destination::Library.index());
    idle(&mut app, 600);
    assert!(rec.calls().is_empty(), "{:?}", rec.calls());
    assert_eq!(enricher.library().work_counts().total(), 0);
    let woke = tv_app::wake::notify_count();
    idle(&mut app, 1500);
    assert_eq!(
        tv_app::wake::notify_count(),
        woke,
        "an idle metadata worker woke the UI"
    );
    tv_app::config::override_config_dir_on_this_thread(None);
}

#[test]
fn items_fill_in_on_the_library_screen_without_the_focus_moving_and_pause_stops_requests() {
    let cfg = tempfile::tempdir().unwrap();
    let media = media_dir("journey", 6);
    let rec = Recorder::new(Duration::from_millis(15));
    let enricher = enricher_for(cfg.path(), rec.clone());
    let mut app = build_app(cfg.path(), &media, &enricher);
    app.open_tab(tv_app::nav::Destination::Library.index());
    pump_until(&mut app, "library titles", |a| {
        !a.library_titles().is_empty()
    });
    app.press(Key::Down);
    let before = app.library_focus().unwrap();
    assert_eq!(filled(&app), 0);

    set_mode_on(&enricher);
    app.metadata_worker().unwrap().nudge();
    pump_until(&mut app, "the first item to fill", |a| filled(a) >= 1);
    assert_eq!(
        app.library_focus().unwrap(),
        before,
        "focus moved while items filled in"
    );
    pump_until(&mut app, "all six items to fill", |a| filled(a) == 6);
    assert_eq!(app.library_focus().unwrap(), before);
    let sent = rec.calls();
    assert!(
        sent.iter()
            .all(|c| !c.contains("tvb-worker") && !c.contains("folder"))
    );
    assert!(sent.iter().any(|c| c.starts_with("search Quiet Harbour")));

    enricher
        .config()
        .set_setting(&tv_store::settings::METADATA_PAUSED, &true)
        .unwrap();
    app.metadata_worker().unwrap().nudge();
    pump_until(&mut app, "the worker to see the pause", |a| {
        a.env.metadata_view.gate == Some(tv_core::metadata::worker::Gate::Paused)
    });
    let extra = media.join("Later Film (2021)");
    std::fs::create_dir_all(&extra).unwrap();
    std::fs::write(extra.join("Later Film (2021).mp4"), "x").unwrap();
    let key = tv_core::media::MediaId::new("folder", "x").to_string();
    enricher
        .library()
        .work_push("folder", &key, "item", 50, "{\"kind\":\"movie\",\"title\":\"Later Film Unseen Cut\",\"year\":2021,\"season\":null,\"episode\":null,\"show\":null}", 1)
        .unwrap();
    app.metadata_worker().unwrap().nudge();
    idle(&mut app, 1200);
    let n = rec.calls().len();
    idle(&mut app, 800);
    assert_eq!(rec.calls().len(), n, "a request went out while paused");

    enricher
        .config()
        .set_setting(&tv_store::settings::METADATA_PAUSED, &false)
        .unwrap();
    app.metadata_worker().unwrap().nudge();
    pump_until(&mut app, "a request after resume", |_| {
        rec.calls().len() > n
    });
    tv_app::config::override_config_dir_on_this_thread(None);
}

fn set_mode_on(e: &Enricher) {
    tv_core::metadata::enricher::set_mode(e.config(), "folder", Mode::Tmdb).unwrap();
}

fn step_ms(app: &mut App) -> f64 {
    let before = tv_app::thread_clock::mark();
    app.step(1.0 / 60.0);
    let span = tv_app::thread_clock::Span::between(&before, &tv_app::thread_clock::mark());
    (span.wall_ms - span.runq_ms).max(0.0)
}

fn p99(mut ms: Vec<f64>) -> f64 {
    ms.sort_by(|a, b| a.total_cmp(b));
    ms[ms.len() * 99 / 100]
}

#[test]
fn ten_thousand_queued_rows_keep_the_frame_inside_the_refresh_interval() {
    let cfg = tempfile::tempdir().unwrap();
    let media = media_dir("perf", 4);
    let rec = Recorder::new(Duration::from_millis(2));
    let enricher = enricher_for(cfg.path(), rec.clone());
    set_mode_on(&enricher);
    let rows: Vec<(String, String)> = (0..10_000)
        .map(|i| {
            let p = format!("{{\"kind\":\"movie\",\"title\":\"Bulk Title {i}\",\"year\":2019,\"season\":null,\"episode\":null,\"show\":null}}");
            (format!("folder:bulk{i}"), p)
        })
        .collect();
    enricher
        .library()
        .work_push_many("folder", &rows, "item", 10, 1)
        .unwrap();
    assert_eq!(enricher.library().work_counts().pending, 10_000);
    let mut app = build_app(cfg.path(), &media, &enricher);
    app.open_tab(tv_app::nav::Destination::Library.index());
    let mut ms: Vec<f64> = Vec::new();
    let working = AtomicBool::new(false);
    let idle_cfg = tempfile::tempdir().unwrap();
    let idle_enricher = enricher_for(idle_cfg.path(), Recorder::new(Duration::ZERO));
    let mut idle_app = build_app(idle_cfg.path(), &media, &idle_enricher);
    idle_app.open_tab(tv_app::nav::Destination::Library.index());
    let baseline = p99((0..240).map(|_| step_ms(&mut idle_app)).collect());
    drop(idle_app);
    tv_app::config::override_config_dir_on_this_thread(Some(cfg.path().to_path_buf()));
    tv_wait::until("240 frames and twenty requests", || {
        ms.push(step_ms(&mut app));
        if app.env.metadata_view.active {
            working.store(true, Ordering::SeqCst);
        }
        std::thread::sleep(Duration::from_millis(4));
        ms.len() >= 240 && rec.count.load(Ordering::SeqCst) > 20
    });
    assert!(working.load(Ordering::SeqCst), "the worker never ran");
    let frames = ms.len();
    let loaded = p99(ms);
    let budget = app.env.ladder.interval_ms() as f64;
    println!(
        "frames {frames} p99 {loaded:.3} ms, without a queue {baseline:.3} ms, budget {budget:.1} ms, requests {}",
        rec.count.load(Ordering::SeqCst)
    );
    assert!(
        loaded < baseline + budget,
        "p99 {loaded} is over the {budget} ms budget above the {baseline} ms this host takes with no queue"
    );
    let _: BTreeMap<String, u32> = BTreeMap::new();
    tv_app::config::override_config_dir_on_this_thread(None);
}
