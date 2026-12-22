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

fn pump_until(a: &mut App, limit: Duration, done: impl Fn(&App) -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < limit {
        a.step(1.0 / 60.0);
        if done(a) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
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
    pump_until(&mut app, Duration::from_millis(600), |_| false);
    assert!(rec.calls().is_empty(), "{:?}", rec.calls());
    assert_eq!(enricher.library().work_counts().total(), 0);
    let woke = tv_app::wake::notify_count();
    pump_until(&mut app, Duration::from_millis(1500), |_| false);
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
    assert!(pump_until(&mut app, Duration::from_secs(5), |a| !a
        .library_titles()
        .is_empty()));
    app.press(Key::Down);
    let before = app.library_focus().unwrap();
    assert_eq!(filled(&app), 0);

    set_mode_on(&enricher);
    app.metadata_worker().unwrap().nudge();
    let first = pump_until(&mut app, Duration::from_secs(10), |a| filled(a) >= 1);
    assert!(first, "no item was filled, calls {:?}", rec.calls());
    assert_eq!(
        app.library_focus().unwrap(),
        before,
        "focus moved while items filled in"
    );
    assert!(pump_until(&mut app, Duration::from_secs(20), |a| filled(a) == 6));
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
    assert!(pump_until(&mut app, Duration::from_secs(20), |a| {
        a.env.metadata_view.gate == Some(tv_core::metadata::worker::Gate::Paused)
    }));
    let extra = media.join("Later Film (2021)");
    std::fs::create_dir_all(&extra).unwrap();
    std::fs::write(extra.join("Later Film (2021).mp4"), "x").unwrap();
    let key = tv_core::media::MediaId::new("folder", "x").to_string();
    enricher
        .library()
        .work_push("folder", &key, "item", 50, "{\"kind\":\"movie\",\"title\":\"Later Film Unseen Cut\",\"year\":2021,\"season\":null,\"episode\":null,\"show\":null}", 1)
        .unwrap();
    app.metadata_worker().unwrap().nudge();
    pump_until(&mut app, Duration::from_millis(1200), |_| false);
    let n = rec.calls().len();
    pump_until(&mut app, Duration::from_millis(800), |_| false);
    assert_eq!(rec.calls().len(), n, "a request went out while paused");

    enricher
        .config()
        .set_setting(&tv_store::settings::METADATA_PAUSED, &false)
        .unwrap();
    app.metadata_worker().unwrap().nudge();
    assert!(pump_until(&mut app, Duration::from_secs(20), |_| rec
        .calls()
        .len()
        > n));
    tv_app::config::override_config_dir_on_this_thread(None);
}

fn set_mode_on(e: &Enricher) {
    tv_core::metadata::enricher::set_mode(e.config(), "folder", Mode::Tmdb).unwrap();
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
    let t = Instant::now();
    let working = AtomicBool::new(false);
    while t.elapsed() < Duration::from_secs(30)
        && (ms.len() < 240 || rec.count.load(Ordering::SeqCst) <= 20)
    {
        let s = Instant::now();
        app.step(1.0 / 60.0);
        ms.push(s.elapsed().as_secs_f64() * 1000.0);
        if app.env.metadata_view.active {
            working.store(true, Ordering::SeqCst);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(working.load(Ordering::SeqCst), "the worker never ran");
    assert!(rec.count.load(Ordering::SeqCst) > 20);
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p50 = ms[ms.len() / 2];
    let p99 = ms[ms.len() * 99 / 100];
    let worst = *ms.last().unwrap();
    let budget = app.env.ladder.interval_ms() as f64;
    println!(
        "frames {} p50 {p50:.3} ms p99 {p99:.3} ms worst {worst:.3} ms budget {budget:.1} ms requests {}",
        ms.len(),
        rec.count.load(Ordering::SeqCst)
    );
    assert!(p99 < budget, "p99 {p99} over the {budget} ms budget");
    let _: BTreeMap<String, u32> = BTreeMap::new();
    tv_app::config::override_config_dir_on_this_thread(None);
}
