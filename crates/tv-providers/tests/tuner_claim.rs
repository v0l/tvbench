#![cfg(feature = "tuner")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tv_core::media::{MediaId, Stream};
use tv_core::provider::*;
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
    foreign: Mutex<Option<u32>>,
}

struct Session(Arc<Box1>, u32);

impl Drop for Session {
    fn drop(&mut self) {
        std::thread::sleep(Duration::from_millis(40));
        self.0.log.lock().unwrap().push(format!("closed {}", self.1));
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
        if held.is_some() || self.0.foreign.lock().unwrap().is_some() {
            return Err(TunerError::Busy);
        }
        *held = Some(tune.freq_khz);
        let n = self.0.open.fetch_add(1, Ordering::SeqCst) + 1;
        self.0.most.fetch_max(n, Ordering::SeqCst);
        self.0.log.lock().unwrap().push(format!("tune {}", tune.freq_khz));
        Ok(Box::new(Session(self.0.clone(), tune.freq_khz)))
    }
    fn stream_url(&self, tune: &Tune, _pids: &[u16]) -> String {
        self.0.log.lock().unwrap().push(format!("play {}", tune.freq_khz));
        "rtsp://fake/".into()
    }
    fn frontends(&self) -> Result<Vec<FrontendStatus>, TunerError> {
        let freq = self.0.held.lock().unwrap().or(*self.0.foreign.lock().unwrap());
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

fn service(key: &str, number: u32, freq: u32) -> Service {
    Service {
        key: key.into(),
        name: key.into(),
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

fn tuner(name: &str, fake: &Arc<Box1>) -> (Arc<Tuner>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("tvb-claim-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir.clone()));
    let book = book::path_for(name);
    ChannelBook {
        services: vec![service("a1", 1, A), service("b1", 2, B)],
        ..ChannelBook::default()
    }
    .save(&book)
    .unwrap();
    let t = Tuner::new(name, "Fake", Arc::new(Fake(fake.clone())))
        .with_paths(book, book::guide_path_for(name))
        .with_dwells(Duration::from_secs(30), Duration::from_secs(30));
    (Arc::new(t), dir)
}

fn ctx() -> Ctx {
    let mut c = Ctx::new(1);
    c.timeout = Duration::from_secs(30);
    c
}

fn wait_for(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(5), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn start_guide(t: &Arc<Tuner>) -> std::thread::JoinHandle<()> {
    let t = t.clone();
    std::thread::spawn(move || {
        let _ = pollster::block_on(t.live().unwrap().background_guide_step(&ctx(), &[]));
    })
}

fn play(t: &Tuner, key: &str, name: &str) -> ProviderResult<Vec<Stream>> {
    let id = MediaId::new(name, key);
    pollster::block_on(Provider::playable(t).unwrap().streams(&ctx(), &id))
}

#[test]
fn a_play_on_another_transponder_waits_for_the_guide_to_close_its_session() {
    let fake = Arc::new(Box1::default());
    let (t, dir) = tuner("claim_play", &fake);
    let guide = start_guide(&t);
    wait_for("guide tune", || fake.open.load(Ordering::SeqCst) == 1);
    let streams = play(&t, "b1", "claim_play").expect("the play must not be refused");
    assert_eq!(streams.len(), 1);
    guide.join().unwrap();
    let log = fake.log.lock().unwrap().clone();
    assert_eq!(log[..3], [format!("tune {A}"), format!("closed {A}"), format!("play {B}")]);
    assert_eq!(fake.most.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn twenty_quick_plays_between_guide_steps_never_fail_or_hold_two_sessions() {
    let fake = Arc::new(Box1::default());
    let (t, dir) = tuner("claim_zap", &fake);
    for i in 0..20 {
        let guide = start_guide(&t);
        wait_for("guide tune", || fake.open.load(Ordering::SeqCst) == 1);
        let key = if i % 2 == 0 { "b1" } else { "a1" };
        play(&t, key, "claim_zap").unwrap_or_else(|e| panic!("play {i} failed: {e}"));
        guide.join().unwrap();
        assert_eq!(fake.open.load(Ordering::SeqCst), 0);
    }
    assert_eq!(fake.most.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(dir);
}

type User = fn(&Arc<Tuner>);

#[test]
fn every_background_user_gives_way_to_a_play() {
    let users: [(&str, User); 3] = [
        ("guide step", |t| {
            let _ = pollster::block_on(t.live().unwrap().background_guide_step(&ctx(), &[]));
        }),
        ("refresh guide", |t| {
            let ids = [MediaId::new("claim_table_refresh", "a1")];
            let _ = pollster::block_on(t.live().unwrap().refresh_guide(&ctx(), &ids));
        }),
        ("now and next", |t| {
            let id = MediaId::new("claim_table_now", "a1");
            let _ = pollster::block_on(t.live().unwrap().now_next_here(&ctx(), &id));
        }),
    ];
    for (name, user) in users {
        let id = match name {
            "guide step" => "claim_table_guide",
            "refresh guide" => "claim_table_refresh",
            _ => "claim_table_now",
        };
        let fake = Arc::new(Box1::default());
        let (t, dir) = tuner(id, &fake);
        let t2 = t.clone();
        let h = std::thread::spawn(move || user(&t2));
        wait_for(name, || fake.open.load(Ordering::SeqCst) == 1);
        let r = play(&t, "b1", id);
        assert!(r.is_ok(), "{name}: {r:?}");
        h.join().unwrap();
        assert_eq!(fake.most.load(Ordering::SeqCst), 1, "{name}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn a_second_play_after_a_play_is_not_refused() {
    let fake = Arc::new(Box1::default());
    let (t, dir) = tuner("claim_second", &fake);
    play(&t, "b1", "claim_second").unwrap();
    play(&t, "a1", "claim_second").unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_foreign_client_is_reported_as_another_client_and_nothing_is_cancelled() {
    let fake = Arc::new(Box1::default());
    let (t, dir) = tuner("claim_foreign", &fake);
    *fake.foreign.lock().unwrap() = Some(A);
    let t0 = Instant::now();
    let err = play(&t, "b1", "claim_foreign").unwrap_err().to_string();
    assert!(err.contains("another client"), "{err}");
    assert!(!err.to_lowercase().contains("no tuner available"), "{err}");
    assert!(t0.elapsed() < Duration::from_secs(2));
    assert!(fake.log.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_yield_wait_is_bounded_when_the_background_never_lets_go() {
    use tv_providers::tuner::claim::claim_for;
    let claim = claim_for("claim_bounded");
    let _hold = claim.background().unwrap();
    let t = Instant::now();
    let turn = claim.take_for_play(Duration::from_millis(80));
    assert!(!turn.released);
    assert!(t.elapsed() < Duration::from_secs(1));
}
