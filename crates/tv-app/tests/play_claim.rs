use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::data::Data;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, Kind, Service};
use tv_providers::tuner::mpegts::Polarisation;
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::status::FrontendStatus;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

const A: u32 = 10_847_000;
const B: u32 = 11_000_000;

#[derive(Default)]
struct Box1 {
    held: Mutex<Option<u32>>,
    log: Mutex<Vec<String>>,
    most: AtomicUsize,
    open: AtomicUsize,
    tunes: AtomicUsize,
    close_held: std::sync::atomic::AtomicBool,
}

struct Session(Arc<Box1>, u32);

impl Drop for Session {
    fn drop(&mut self) {
        tv_wait::until("the close to be let go", || {
            !self.0.close_held.load(Ordering::SeqCst)
        });
        self.0
            .log
            .lock()
            .unwrap()
            .push(format!("closed {}", self.1));
        *self.0.held.lock().unwrap() = None;
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

impl TsStream for Session {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        std::thread::sleep(wait.min(Duration::from_millis(5)));
        Err(TunerError::Timeout)
    }
    fn signal(&self) -> Option<Reading> {
        None
    }
}

struct Fake(Arc<Box1>);

impl TunerBackend for Fake {
    fn kind(&self) -> &'static str {
        "fake"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 1)],
        })
    }
    fn open(&self, tune: &Tune, _pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        let mut held = self.0.held.lock().unwrap();
        if held.is_some() {
            return Err(TunerError::Busy);
        }
        *held = Some(tune.freq_khz);
        let n = self.0.open.fetch_add(1, Ordering::SeqCst) + 1;
        self.0.most.fetch_max(n, Ordering::SeqCst);
        self.0.tunes.fetch_add(1, Ordering::SeqCst);
        self.0
            .log
            .lock()
            .unwrap()
            .push(format!("tune {}", tune.freq_khz));
        Ok(Box::new(Session(self.0.clone(), tune.freq_khz)))
    }
    fn stream_url(&self, tune: &Tune, _pids: &[u16]) -> String {
        self.0
            .log
            .lock()
            .unwrap()
            .push(format!("play {}", tune.freq_khz));
        "http://127.0.0.1:1/x".into()
    }
    fn frontends(&self) -> Result<Vec<FrontendStatus>, TunerError> {
        let freq = *self.0.held.lock().unwrap();
        Ok(vec![FrontendStatus {
            index: 0,
            name: "fe".into(),
            system: freq.map(|_| System::DvbS2),
            in_use: freq.is_some(),
            freq_khz: freq.unwrap_or(0),
            reading: Reading::default(),
            has_reading: false,
        }])
    }
}

fn service(number: u32, freq: u32) -> Service {
    Service {
        key: format!("s{number}"),
        name: format!("Channel {number}"),
        number,
        kind: Kind::Tv,
        scrambled: false,
        service_id: number as u16,
        tune: Some(Tune::satellite(freq, Polarisation::Vertical, 23_000, true)),
        pids: vec![],
        url: None,
        provider: String::new(),
        bouquets: Vec::new(),
        lcn: None,
        hd: false,
    }
}

fn app(
    name: &str,
    fake: &Arc<Box1>,
    rows: u32,
    guide_background: bool,
) -> (App, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("tvb-playclaim-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir.clone()));
    tv_app::live_prefs::LivePrefs {
        guide_background,
        ..Default::default()
    }
    .save(&dir);
    let services = (1..=rows)
        .map(|n| service(n, if n % 2 == 1 { A } else { B }))
        .collect();
    ChannelBook {
        services,
        ..ChannelBook::default()
    }
    .save(&book::path_for("pc"))
    .unwrap();
    let mut r = Registry::new();
    r.add_instance(
        ProviderEntry {
            id: "pc".into(),
            kind: "tuner".into(),
            enabled: true,
            name: Some("Air".into()),
            url: None,
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(
            Tuner::new("pc", "Air", Arc::new(Fake(fake.clone())))
                .with_paths(book::path_for("pc"), book::guide_path_for("pc"))
                .with_dwells(Duration::from_secs(60), Duration::from_millis(100)),
        ),
    );
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.persist_to(&dir);
    a.wait_loaded();
    (a, dir)
}

fn run_until(a: &mut App, what: &str, mut f: impl FnMut(&mut App) -> bool) {
    tv_wait::until(what, || {
        a.step(1.0 / 60.0);
        f(a)
    });
}

#[test]
fn selecting_a_channel_on_another_transponder_while_the_guide_reads_plays_without_a_busy_toast() {
    let fake = Arc::new(Box1::default());
    let (mut a, dir) = app("select", &fake, 4, true);
    a.open_tab(tv_app::nav::Destination::Live.index());
    a.settle(10.5);
    run_until(&mut a, "the guide to hold the frontend", |_| {
        fake.open.load(Ordering::SeqCst) == 1
    });
    let held = fake.held.lock().unwrap().unwrap();
    run_until(&mut a, "the channel list", |a| {
        a.live_view()
            .is_some_and(|v| !v.loading && v.model.count() > 0)
    });
    a.live_view_mut().unwrap().model.jump_to_row(0);
    if held == A {
        a.press(Key::Down);
    }
    fake.close_held.store(true, Ordering::SeqCst);
    a.press(Key::Select);
    assert!(a.playing.is_some(), "Select on a channel did not start it");
    for _ in 0..30 {
        a.step(1.0 / 60.0);
    }
    let played = |fake: &Box1| {
        let log = fake.log.lock().unwrap();
        log.iter().any(|l| l.starts_with("play"))
    };
    assert!(
        !played(&fake),
        "the play went out before the frontend closed"
    );
    fake.close_held.store(false, Ordering::SeqCst);
    run_until(&mut a, "the play", |_| played(&fake));
    a.settle(0.5);
    let log = fake.log.lock().unwrap().clone();
    let want = if held == A { B } else { A };
    let play_at = log
        .iter()
        .position(|l| *l == format!("play {want}"))
        .unwrap();
    let closed_at = log
        .iter()
        .position(|l| *l == format!("closed {held}"))
        .unwrap();
    assert!(closed_at < play_at, "{log:?}");
    assert_eq!(fake.most.load(Ordering::SeqCst), 1, "{log:?}");
    assert!(a.playing.is_some());
    let toast = a.toast_text().unwrap_or_default().to_string();
    assert!(!toast.contains("No free tuner"), "{toast}");
    assert!(
        a.playback.last_failure().is_none(),
        "{:?}",
        a.playback.last_failure()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn scrolling_two_hundred_rows_of_the_live_list_never_tunes() {
    let fake = Arc::new(Box1::default());
    let (mut a, dir) = app("scroll", &fake, 250, false);
    a.open_tab(tv_app::nav::Destination::Live.index());
    a.settle(1.0);
    for _ in 0..200 {
        a.press(Key::Down);
        a.step(1.0 / 60.0);
    }
    a.settle(3.0);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        fake.tunes.load(Ordering::SeqCst),
        0,
        "{:?}",
        fake.log.lock().unwrap()
    );
    assert!(a.playing.is_none());
    let _ = std::fs::remove_dir_all(dir);
}
