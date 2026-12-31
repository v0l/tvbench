#![cfg(feature = "tuner")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod common;
use common::vclock::VClock;

use tv_core::media::MediaId;
use tv_core::provider::{Ctx, Provider};
use tv_providers::tuner::background::{GuideState, state_path_for};
use tv_providers::tuner::book::{self, ChannelBook, GuideCache, Kind, Service};
use tv_providers::tuner::guide::{GuideBuilder, READ_SLICE_MS};
use tv_providers::tuner::mpegts::{PACKET, Polarisation, SectionReader};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::scan::Clock;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

const CAPTURE: &[u8] = include_bytes!("fixtures/satip/astra_10847_v_tables.ts");

#[derive(Default)]
struct Log {
    tunes: Mutex<Vec<u32>>,
    open: AtomicUsize,
    reads: AtomicUsize,
    longest_wait: Mutex<Duration>,
    on_read: Mutex<Option<Box<dyn Fn() + Send>>>,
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
        self.log.reads.fetch_add(1, Ordering::SeqCst);
        let mut longest = self.log.longest_wait.lock().unwrap();
        *longest = longest.max(wait);
        drop(longest);
        if let Some(f) = self.log.on_read.lock().unwrap().as_ref() {
            f();
        }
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
        String::new()
    }
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-bg-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    book::set_dir(Some(d.clone()));
    d
}

fn capture_service_ids() -> Vec<u16> {
    let mut reader = SectionReader::new();
    let mut ids = Vec::new();
    let mut b = GuideBuilder::new(&["eng"]);
    for p in CAPTURE.chunks(PACKET) {
        for (_, s) in reader.push(p) {
            b.push_section(&s);
        }
    }
    for e in b.finish() {
        if !ids.contains(&e.service_id) {
            ids.push(e.service_id);
        }
    }
    ids
}

fn service(key: &str, sid: u16, freq: u32, pol: Polarisation) -> Service {
    Service {
        key: key.into(),
        name: key.into(),
        number: sid as u32,
        kind: Kind::Tv,
        scrambled: false,
        service_id: sid,
        tune: Some(Tune::satellite(freq, pol, 23_000, true)),
        pids: vec![],
        url: None,
        provider: String::new(),
        bouquets: Vec::new(),
        lcn: None,
        hd: false,
    }
}

fn setup(name: &str, log: Arc<Log>) -> (std::path::PathBuf, Tuner, Vec<u16>) {
    let d = dir(name);
    let ids = capture_service_ids();
    assert!(ids.len() >= 3, "{ids:?}");
    let mut services: Vec<Service> = ids
        .iter()
        .map(|sid| service(&format!("s{sid}"), *sid, 10_847_000, Polarisation::Vertical))
        .collect();
    services.push(service("far1", 9001, 11_000_000, Polarisation::Horizontal));
    services.push(service("far2", 9002, 11_100_000, Polarisation::Horizontal));
    ChannelBook {
        services,
        ..ChannelBook::default()
    }
    .save(&book::path_for("bg"))
    .unwrap();
    let t = Tuner::new("bg", "Air", Arc::new(Air(log)))
        .with_paths(book::path_for("bg"), book::guide_path_for("bg"))
        .with_dwells(Duration::from_millis(400), Duration::from_millis(400));
    (d, t, ids)
}

fn step(t: &Tuner) -> tv_core::provider::GuideProgress {
    pollster::block_on(t.live().unwrap().background_guide_step(&Ctx::new(1), &[])).unwrap()
}

#[test]
fn the_background_step_visits_the_biggest_transponder_first_and_fills_several_services() {
    let log = Arc::new(Log::default());
    let (d, t, ids) = setup("fill", log.clone());
    let p = step(&t);
    assert_eq!(p.total, 3);
    assert_eq!(p.done, 1);
    assert!(!p.complete);
    assert!(p.events_read > 10, "{p:?}");
    assert_eq!(log.tunes.lock().unwrap().as_slice(), &[10_847_000]);
    let live = t.live().unwrap();
    let wanted: Vec<MediaId> = ids
        .iter()
        .map(|s| MediaId::new("bg", format!("s{s}")))
        .collect();
    let got = pollster::block_on(live.guides(&Ctx::new(1), &wanted)).unwrap();
    let filled = got.iter().filter(|(_, g)| !g.is_empty()).count();
    assert!(filled >= 3, "{filled} services filled of {}", got.len());
    let mut p = step(&t);
    for _ in 0..3 {
        if p.complete {
            break;
        }
        p = step(&t);
    }
    assert!(p.complete && p.last_complete.is_some(), "{p:?}");
    assert_eq!(p.done, p.total);
    let _ = std::fs::remove_dir_all(d);
}

struct Looping {
    lap: Vec<u8>,
    lap_time: Duration,
    fresh_each_lap: bool,
    clock: VClock,
}

struct LoopFeed {
    lap: Vec<u8>,
    lap_time: Duration,
    fresh_each_lap: bool,
    clock: VClock,
    started: u64,
    sent_laps: u32,
}

impl TsStream for LoopFeed {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        let lap_ms = self.lap_time.as_millis().max(1) as u64;
        let due = ((self.clock.ms() - self.started) / lap_ms) as u32 + 1;
        let silent = self.lap.is_empty() && !self.fresh_each_lap;
        if silent || self.sent_laps >= due {
            self.clock.advance(wait);
            return Err(TunerError::Timeout);
        }
        self.sent_laps += 1;
        if !self.fresh_each_lap {
            return Ok(self.lap.clone());
        }
        use tv_providers::tuner::mpegts::build::*;
        let text = short_event_descriptor("eng", b"Later", b"");
        let start = 1_800_000_000 + i64::from(self.sent_laps) * 3600;
        let section = numbered(
            &eit(0x50, 6941, 7, 2, &[event(9, start, 1800, &text)]),
            (self.sent_laps % 200) as u8,
            255,
        );
        let mut counter = (self.sent_laps % 16) as u8;
        Ok(packets(0x12, &section, &mut counter))
    }
    fn signal(&self) -> Option<Reading> {
        None
    }
}

impl TunerBackend for Looping {
    fn kind(&self) -> &'static str {
        "loop"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 1)],
        })
    }
    fn open(&self, _tune: &Tune, _pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        Ok(Box::new(LoopFeed {
            lap: self.lap.clone(),
            lap_time: self.lap_time,
            fresh_each_lap: self.fresh_each_lap,
            clock: self.clock.clone(),
            started: self.clock.ms(),
            sent_laps: 0,
        }))
    }
    fn stream_url(&self, _tune: &Tune, _pids: &[u16]) -> String {
        String::new()
    }
}

fn astra() -> Tune {
    service("x", 1, 10_847_000, Polarisation::Vertical)
        .tune
        .unwrap()
}

#[test]
fn a_transponder_is_left_once_its_guide_has_come_round_not_after_the_whole_allowance() {
    use tv_providers::tuner::guide::listen;
    let allowance = Duration::from_millis(1500);
    let lap_time = Duration::from_millis(60);

    let clock = VClock::default();
    let looping = Looping {
        lap: CAPTURE.to_vec(),
        lap_time,
        fresh_each_lap: false,
        clock: clock.clone(),
    };
    let mut whole = GuideBuilder::new(&["eng"]);
    let mut reader = SectionReader::new();
    for p in CAPTURE.chunks(PACKET) {
        for (_, s) in reader.push(p) {
            whole.push_section(&s);
        }
    }
    let mut early = GuideBuilder::new(&["eng"]);
    listen(&looping, &astra(), allowance, &mut early, &clock).unwrap();
    let took = clock.now();
    assert!(
        took < allowance / 3,
        "a {} ms carousel was listened to for {} ms of a {} ms allowance",
        lap_time.as_millis(),
        took.as_millis(),
        allowance.as_millis()
    );
    assert_eq!(early.len(), whole.len(), "nothing of the guide is lost");
    assert!(early.len() > 10);

    let growing = Looping {
        lap: Vec::new(),
        lap_time,
        fresh_each_lap: true,
        clock: clock.clone(),
    };
    let mut long = GuideBuilder::new(&["eng"]);
    let started = clock.now();
    let short_allowance = Duration::from_millis(400);
    listen(&growing, &astra(), short_allowance, &mut long, &clock).unwrap();
    assert!(
        clock.now() - started >= short_allowance,
        "a guide that is still bringing new programmes is read for the whole allowance"
    );
    assert!(long.len() >= 4, "{} programmes", long.len());

    let silent = Looping {
        lap: Vec::new(),
        lap_time,
        fresh_each_lap: false,
        clock: clock.clone(),
    };
    let mut nothing = GuideBuilder::new(&["eng"]);
    let lock_wait = tv_providers::tuner::scan::Collect::default().lock_wait;
    let started = clock.now();
    let mut dark = astra();
    dark.freq_khz = 11_000_000;
    listen(&silent, &dark, lock_wait * 3, &mut nothing, &clock).unwrap();
    let took = clock.now() - started;
    assert!(
        took >= lock_wait && took <= lock_wait + Duration::from_millis(READ_SLICE_MS),
        "a transponder that sends nothing is left after the {} ms lock wait, not {} ms",
        lock_wait.as_millis(),
        took.as_millis()
    );
    assert!(nothing.is_empty());
}

#[test]
fn a_restart_resumes_where_it_stopped_and_keeps_the_cache() {
    let log = Arc::new(Log::default());
    let (d, t, ids) = setup("resume", log.clone());
    step(&t);
    let cached = GuideCache::load(&book::guide_path_for("bg")).entries.len();
    assert!(cached > 10);
    let state = GuideState::load(&state_path_for(&book::guide_path_for("bg")));
    assert_eq!(state.visited.len(), 1);
    drop(t);

    let log2 = Arc::new(Log::default());
    let again = Tuner::new("bg", "Air", Arc::new(Air(log2.clone())))
        .with_paths(book::path_for("bg"), book::guide_path_for("bg"))
        .with_dwells(Duration::from_millis(100), Duration::from_millis(100));
    let first = pollster::block_on(
        again
            .live()
            .unwrap()
            .guides(&Ctx::new(1), &[MediaId::new("bg", format!("s{}", ids[0]))]),
    )
    .unwrap();
    assert_eq!(first.len(), 1);
    assert!(!first[0].1.is_empty(), "the cache is read after a restart");
    step(&again);
    let tuned = log2.tunes.lock().unwrap().clone();
    assert_eq!(tuned.len(), 1);
    assert_ne!(
        tuned[0], 10_847_000,
        "the finished transponder is not read again"
    );
    let _ = std::fs::remove_dir_all(d);
}

const DWELL: Duration = Duration::from_secs(3600);

#[test]
fn a_cancelled_step_stops_reading_within_one_frame_and_does_not_mark_the_transponder_done() {
    let log = Arc::new(Log::default());
    let (d, t, _) = setup("cancel", log.clone());
    let ctx = Ctx::new(7);
    let cancel = ctx.cancel.clone();
    *log.on_read.lock().unwrap() = Some(Box::new(move || cancel.cancel()));
    let slow = t.with_dwells(DWELL, DWELL);
    let r = pollster::block_on(slow.live().unwrap().background_guide_step(&ctx, &[]));
    assert_eq!(r, Err(tv_core::provider::ProviderError::Cancelled));
    assert_eq!(*log.tunes.lock().unwrap(), vec![10_847_000]);
    assert_eq!(
        log.reads.load(Ordering::SeqCst),
        1,
        "nothing is read after the cancel"
    );
    assert!(
        *log.longest_wait.lock().unwrap() <= Duration::from_millis(READ_SLICE_MS),
        "one read never blocks for more than a frame"
    );
    assert_eq!(log.open.load(Ordering::SeqCst), 0, "the tuner is released");
    let state = GuideState::load(&state_path_for(&book::guide_path_for("bg")));
    assert!(state.visited.is_empty(), "{state:?}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn services_the_xmltv_guide_covers_are_skipped_and_it_wins_for_them() {
    let log = Arc::new(Log::default());
    let (d, t, ids) = setup("xmltv", log.clone());
    let xml = d.join("guide.xml");
    std::fs::write(
        &xml,
        "<tv><programme start=\"20270115100000 +0000\" stop=\"20270115110000 +0000\" channel=\"9001\"><title>Invented</title></programme><programme start=\"20270115100000 +0000\" stop=\"20270115110000 +0000\" channel=\"9002\"><title>Invented two</title></programme></tv>",
    )
    .unwrap();
    let t = t.with_xmltv(Some(xml.to_string_lossy().into()));
    let p = step(&t);
    assert_eq!(
        p.total, 1,
        "only the transponder xmltv does not cover is visited: {p:?}"
    );
    assert_eq!(log.tunes.lock().unwrap().as_slice(), &[10_847_000]);
    let live = t.live().unwrap();
    let far = MediaId::new("bg", "far1");
    let g = pollster::block_on(live.guide(&Ctx::new(1), &far)).unwrap();
    assert_eq!(g[0].title, "Invented");
    let filled = MediaId::new("bg", format!("s{}", ids[0]));
    let g = pollster::block_on(live.guide(&Ctx::new(1), &filled)).unwrap();
    assert!(
        !g.is_empty(),
        "services xmltv lacks are filled from the air"
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_transponder_whose_services_xmltv_fully_covers_is_never_tuned() {
    let log = Arc::new(Log::default());
    let (d, t, ids) = setup("xmltvskip", log.clone());
    let xml = d.join("guide.xml");
    let mut body = String::from("<tv>");
    for sid in &ids {
        body.push_str(&format!("<programme start=\"20270115100000 +0000\" stop=\"20270115110000 +0000\" channel=\"{sid}\"><title>Invented {sid}</title></programme>"));
    }
    body.push_str("</tv>");
    std::fs::write(&xml, body).unwrap();
    let t = t.with_xmltv(Some(xml.to_string_lossy().into()));
    let mut p = step(&t);
    for _ in 0..4 {
        if p.complete {
            break;
        }
        p = step(&t);
    }
    assert_eq!(p.total, 2, "{p:?}");
    let tuned = log.tunes.lock().unwrap().clone();
    assert!(
        !tuned.contains(&10_847_000),
        "the covered transponder was tuned: {tuned:?}"
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn now_and_next_reads_the_tuned_transponder_and_remembers_the_channel_as_watched() {
    let log = Arc::new(Log::default());
    let (d, t, ids) = setup("nownext", log.clone());
    let id = MediaId::new("bg", format!("s{}", ids[0]));
    let n = pollster::block_on(t.live().unwrap().now_next_here(&Ctx::new(1), &id)).unwrap();
    assert!(n > 0);
    let state = GuideState::load(&state_path_for(&book::guide_path_for("bg")));
    assert_eq!(
        state.watched.first().map(String::as_str),
        Some(id.id.as_str())
    );
    let _ = std::fs::remove_dir_all(d);
}
