use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::data::Data;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, GuideCache, Kind, Service};
use tv_providers::tuner::mpegts::{PACKET, Polarisation};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

const CAPTURE: &[u8] =
    include_bytes!("../../tv-providers/tests/fixtures/satip/astra_10847_v_tables.ts");

#[derive(Default)]
struct Log {
    tunes: Mutex<Vec<u32>>,
    open: AtomicUsize,
}

struct Air(Arc<Log>);

struct Feed {
    log: Arc<Log>,
    data: Vec<u8>,
    at: usize,
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.log.open.fetch_sub(1, Ordering::SeqCst);
    }
}

impl TsStream for Feed {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        if self.at >= self.data.len() {
            std::thread::sleep(wait.min(Duration::from_millis(5)));
            return Err(TunerError::Timeout);
        }
        let end = (self.at + PACKET * 7).min(self.data.len());
        let out = self.data[self.at..end].to_vec();
        self.at = end;
        Ok(out)
    }
    fn signal(&self) -> Option<Reading> {
        None
    }
}

impl TunerBackend for Air {
    fn kind(&self) -> &'static str {
        "air"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 1)],
        })
    }
    fn open(&self, tune: &Tune, _pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        self.0.tunes.lock().unwrap().push(tune.freq_khz);
        self.0.open.fetch_add(1, Ordering::SeqCst);
        let data = if tune.freq_khz == 10_847_000 {
            CAPTURE.to_vec()
        } else {
            Vec::new()
        };
        Ok(Box::new(Feed {
            log: self.0.clone(),
            data,
            at: 0,
        }))
    }
    fn stream_url(&self, _tune: &Tune, _pids: &[u16]) -> String {
        "http://127.0.0.1:1/".into()
    }
}

fn service(key: &str, number: u32, sid: u16, freq: u32, pol: Polarisation) -> Service {
    Service {
        key: key.into(),
        name: key.into(),
        number,
        kind: Kind::Tv,
        scrambled: false,
        service_id: sid,
        tune: Some(Tune::satellite(freq, pol, 23_000, true)),
        pids: vec![],
        url: Some("http://127.0.0.1:1/x".into()),
        provider: String::new(),
        bouquets: Vec::new(),
        lcn: None,
        hd: false,
    }
}

fn app(name: &str, log: Arc<Log>) -> (App, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("tvb-bgapp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    app_in(&dir, log, true)
}

fn app_in(dir: &std::path::Path, log: Arc<Log>, write_book: bool) -> (App, std::path::PathBuf) {
    let dir = dir.to_path_buf();
    book::set_dir(Some(dir.clone()));
    let mut services = vec![];
    let mut sids = Vec::new();
    {
        let mut reader = tv_providers::tuner::mpegts::SectionReader::new();
        let mut b = tv_providers::tuner::guide::GuideBuilder::new(&["eng"]);
        for p in CAPTURE.chunks(PACKET) {
            for (_, s) in reader.push(p) {
                b.push_section(&s);
            }
        }
        for e in b.finish() {
            if !sids.contains(&e.service_id) {
                sids.push(e.service_id);
            }
        }
    }
    for (i, sid) in sids.iter().enumerate() {
        services.push(service(
            &format!("s{sid}"),
            i as u32 + 1,
            *sid,
            10_847_000,
            Polarisation::Vertical,
        ));
    }
    services.push(service(
        "far",
        90,
        9001,
        11_000_000,
        Polarisation::Horizontal,
    ));
    if write_book {
        ChannelBook {
            services,
            ..ChannelBook::default()
        }
        .save(&book::path_for("bg"))
        .unwrap();
    }
    let mut r = Registry::new();
    r.add_instance(
        ProviderEntry {
            id: "bg".into(),
            kind: "tuner".into(),
            enabled: true,
            name: Some("Air".into()),
            url: None,
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(
            Tuner::new("bg", "Air", Arc::new(Air(log)))
                .with_paths(book::path_for("bg"), book::guide_path_for("bg"))
                .with_dwells(Duration::from_millis(300), Duration::from_millis(300)),
        ),
    );
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.persist_to(&dir);
    a.wait_loaded();
    (a, dir)
}

fn run_until(a: &mut App, what: &str, mut f: impl FnMut(&mut App) -> bool) {
    for _ in 0..1500 {
        a.step(1.0 / 60.0);
        if f(a) {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    panic!("timed out waiting for {what}");
}

fn cached() -> usize {
    GuideCache::load(&book::guide_path_for("bg")).entries.len()
}

#[test]
fn the_guide_fills_in_the_background_with_no_key_press_yields_on_a_tune_and_resumes() {
    let log = Arc::new(Log::default());
    let (mut a, dir) = app("journey", log.clone());
    a.open_tab(tv_app::nav::Destination::Live.index());
    a.settle(0.2);
    assert_eq!(cached(), 0, "the book has channels and no events");
    a.settle(10.5);
    run_until(&mut a, "the first transponder", |_| cached() > 10);
    run_until(&mut a, "the grid to show events", |a| {
        a.live_view().is_some_and(|v| {
            v.model
                .channels()
                .iter()
                .filter(|c| !c.events.is_empty())
                .count()
                >= 3
        })
    });
    assert!(
        a.live_view()
            .unwrap()
            .guide_status()
            .contains("Guide updating")
            || a.live_view().unwrap().guide_status().contains("Guide"),
        "{}",
        a.live_view().unwrap().guide_status()
    );
    assert_eq!(a.live_view().unwrap().refreshes_started, 0);

    let tunes_before = log.tunes.lock().unwrap().len();
    run_until(&mut a, "a tuner opening", |_| {
        log.open.load(Ordering::SeqCst) == 1
    });
    let id = a.live_view().unwrap().model.channel(0).unwrap().id.clone();
    a.live_view_mut().unwrap().model.jump_to_row(0);
    a.press(Key::Down);
    a.press(Key::Select);
    a.settle(0.1);
    let _ = (tunes_before, id);
    assert!(a.playing.is_some());
    let at_tune = log.tunes.lock().unwrap().len();
    run_until(&mut a, "the worker to let go", |_| {
        log.open.load(Ordering::SeqCst) <= 1
    });
    std::thread::sleep(Duration::from_millis(200));
    a.settle(2.0);
    assert!(!a.guide.running(), "no background read while watching");
    assert!(
        log.tunes.lock().unwrap().len() <= at_tune + 1,
        "only the now and next read on the watched transponder"
    );
    let steps = a.guide.steps_started;
    a.settle(15.0);
    assert_eq!(
        a.guide.steps_started, steps,
        "paused for as long as the stream plays"
    );

    a.press(Key::Back);
    a.press(Key::Back);
    a.settle(0.5);
    assert!(a.playing.is_none());
    a.settle(10.5);
    run_until(&mut a, "the worker to resume", |a| {
        a.guide.steps_started > steps
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_restart_shows_the_cached_guide_at_once() {
    let log = Arc::new(Log::default());
    let (mut a, dir) = app("restart", log.clone());
    a.open_tab(tv_app::nav::Destination::Live.index());
    a.settle(10.5);
    run_until(&mut a, "the first transponder", |_| cached() > 10);
    drop(a);

    let log2 = Arc::new(Log::default());
    tv_app::live_prefs::LivePrefs {
        guide_background: false,
        ..Default::default()
    }
    .save(&dir);
    let (mut b, _) = app_in(&dir, log2.clone(), false);
    b.open_tab(tv_app::nav::Destination::Live.index());
    run_until(&mut b, "events from the cache", |b| {
        b.live_view().is_some_and(|v| {
            v.model
                .channels()
                .iter()
                .filter(|c| !c.events.is_empty())
                .count()
                >= 3
        })
    });
    assert!(
        log2.tunes.lock().unwrap().is_empty(),
        "no tuner needed to show the cache"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tuner_with_no_transponders_is_asked_once_a_minute_not_every_frame() {
    let log = Arc::new(Log::default());
    let dir = std::env::temp_dir().join(format!("tvb-bgapp-{}-empty", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut a, dir) = app_in(&dir, log, false);
    a.open_tab(tv_app::nav::Destination::Live.index());
    a.settle(10.5);
    for _ in 0..60 {
        a.settle(1.0);
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(a.guide.steps_started >= 1, "the worker never asked");
    assert!(
        a.guide.steps_started <= 3,
        "{} steps in a simulated minute",
        a.guide.steps_started
    );
    let _ = std::fs::remove_dir_all(dir);
}
