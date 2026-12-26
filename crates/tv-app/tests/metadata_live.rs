use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tv_app::app::App;
use tv_app::metadata_runner::Options;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::{ImageKind, MediaId};
use tv_core::metadata::enricher::{Enricher, Services, set_mode, system_clock};
use tv_core::metadata::worker::LogoSet;
use tv_core::metadata::*;

const T0: i64 = 1_800_000_000;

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
        Some(format!(
            "https://logos.example/{}.png",
            key.replace(' ', "_")
        ))
    }
}

fn lineup() -> Vec<EpgChannel> {
    let rows = [
        ("Channel A", "Harbour Lights: S01E02"),
        ("Channel B", "Harbour Lights: S01E03"),
        ("Channel C", "Quiet Orchard: S02E01"),
    ];
    rows.iter()
        .enumerate()
        .map(|(i, (name, title))| {
            let mut c = EpgChannel::new(MediaId::new("sat", format!("c{i}")), 100 + i as u32, name);
            c.events = vec![EpgEvent {
                start: T0 - 600,
                end: T0 + 3000,
                title: (*title).into(),
                description: "Drama.".into(),
                genre: "Drama".into(),
                rating: String::new(),
                crid_series: String::new(),
                crid_episode: String::new(),
            }];
            c.guide_loaded = true;
            c
        })
        .collect()
}

struct Rig {
    app: App,
    rec: Arc<Recorder>,
    enricher: Enricher,
    fetched: Arc<Mutex<Vec<String>>>,
    _dir: tempfile::TempDir,
}

fn rig(on: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(dir.path().to_path_buf()));
    let config = tv_core::store::config_store(dir.path()).unwrap();
    let library = tv_core::store::library_store(dir.path()).unwrap();
    let rec = Arc::new(Recorder {
        calls: Mutex::new(Vec::new()),
        searches: AtomicUsize::new(0),
    });
    let r = rec.clone();
    let services: Services = Arc::new(move |_| Some(r.clone() as Arc<dyn MetadataService>));
    let enricher = Enricher::new(config, library, services, system_clock());
    if on {
        set_mode(enricher.config(), "sat", Mode::Tmdb).unwrap();
    }
    let fetched = Arc::new(Mutex::new(Vec::new()));
    let f = fetched.clone();
    let options = Options {
        power: Arc::new(tv_app::power_gate::NoPowerInfo),
        logos: Some(Arc::new(Logos)),
        fetcher: Some(Arc::new(move |u: &str| {
            f.lock().unwrap().push(u.to_string());
            Ok(Vec::new())
        })),
    };
    let mut app = App::new();
    app.wait_loaded();
    app.start_metadata_with(enricher.clone(), Arc::new(Sink::default()), options);
    app.open_live_with_model(EpgModel::new(lineup(), T0, 3 * 3600));
    app.live_view_mut()
        .unwrap()
        .set_clock_offset(T0 - tv_app::view_details::now_secs());
    Rig {
        app,
        rec,
        enricher,
        fetched,
        _dir: dir,
    }
}

fn pump(a: &mut App, ms: u64) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        a.step(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn pump_until(a: &mut App, what: &str, done: impl Fn() -> bool) {
    tv_wait::until(what, || {
        a.step(1.0 / 60.0);
        done()
    });
}

#[test]
fn live_channels_and_programmes_are_looked_up_once_per_title_and_nothing_goes_out_when_off() {
    let mut off = rig(false);
    pump(&mut off.app, 800);
    assert!(off.rec.calls.lock().unwrap().is_empty());
    assert!(off.fetched.lock().unwrap().is_empty());
    assert_eq!(off.enricher.library().work_counts().total(), 0);
    drop(off);

    let mut on = rig(true);
    let rec = on.rec.clone();
    pump_until(&mut on.app, "the metadata lookups to finish", || {
        let n = on.enricher.library().work_counts();
        n.total() > 0 && n.open() == 0
    });
    let calls = rec.calls.lock().unwrap().clone();
    let searches: Vec<&String> = calls.iter().filter(|c| c.starts_with("search")).collect();
    assert_eq!(
        searches.len(),
        2,
        "two titles for three channels: {calls:?}"
    );
    assert!(searches.iter().any(|c| c.contains("Harbour Lights")));
    assert!(searches.iter().any(|c| c.contains("Quiet Orchard")));
    assert!(
        calls
            .iter()
            .all(|c| !c.contains("sat") && !c.contains("c0"))
    );
    let logos = on.fetched.lock().unwrap().clone();
    assert_eq!(logos.len(), 3, "{logos:?}");
    assert!(
        logos
            .iter()
            .all(|u| u.starts_with("https://logos.example/"))
    );

    let before = rec.calls.lock().unwrap().len();
    for _ in 0..3 {
        on.app.live_view_mut().unwrap();
        pump(&mut on.app, 2300);
    }
    assert_eq!(
        rec.calls.lock().unwrap().len(),
        before,
        "re-visiting channels called the service again"
    );
    tv_app::config::override_config_dir_on_this_thread(None);
    let _ = Path::new("");
}
