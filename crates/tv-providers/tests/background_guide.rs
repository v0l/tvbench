#![cfg(feature = "tuner")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tv_core::media::MediaId;
use tv_core::provider::{Ctx, Provider};
use tv_providers::tuner::background::{GuideState, state_path_for};
use tv_providers::tuner::book::{self, ChannelBook, GuideCache, Kind, Service};
use tv_providers::tuner::guide::GuideBuilder;
use tv_providers::tuner::mpegts::{PACKET, Polarisation, SectionReader};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

const CAPTURE: &[u8] = include_bytes!("fixtures/satip/astra_10847_v_tables.ts");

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
    let wanted: Vec<MediaId> = ids.iter().map(|s| MediaId::new("bg", format!("s{s}"))).collect();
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
    assert_ne!(tuned[0], 10_847_000, "the finished transponder is not read again");
    let _ = std::fs::remove_dir_all(d);
}

const DWELL: Duration = Duration::from_secs(30);

#[test]
fn a_cancelled_step_stops_reading_within_one_frame_and_does_not_mark_the_transponder_done() {
    let log = Arc::new(Log::default());
    let (d, t, _) = setup("cancel", log.clone());
    let t = Arc::new(t);
    let ctx = Ctx::new(7);
    let cancel = ctx.cancel.clone();
    let t2 = t.clone();
    let slow = Tuner::new("bg", "Air", Arc::new(Air(log.clone())))
        .with_paths(book::path_for("bg"), book::guide_path_for("bg"))
        .with_dwells(DWELL, DWELL);
    drop(t2);
    let slow = Arc::new(slow);
    let s2 = slow.clone();
    let worker = std::thread::spawn(move || {
        pollster::block_on(s2.live().unwrap().background_guide_step(&ctx, &[]))
    });
    let began = Instant::now();
    while log.open.load(Ordering::SeqCst) == 0 && began.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(log.open.load(Ordering::SeqCst), 1);
    cancel.cancel();
    let at = Instant::now();
    let r = worker.join().unwrap();
    assert!(at.elapsed() < DWELL, "the cancel waited out the dwell: {:?}", at.elapsed());
    assert_eq!(r, Err(tv_core::provider::ProviderError::Cancelled));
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
    assert_eq!(p.total, 1, "only the transponder xmltv does not cover is visited: {p:?}");
    assert_eq!(log.tunes.lock().unwrap().as_slice(), &[10_847_000]);
    let live = t.live().unwrap();
    let far = MediaId::new("bg", "far1");
    let g = pollster::block_on(live.guide(&Ctx::new(1), &far)).unwrap();
    assert_eq!(g[0].title, "Invented");
    let filled = MediaId::new("bg", format!("s{}", ids[0]));
    let g = pollster::block_on(live.guide(&Ctx::new(1), &filled)).unwrap();
    assert!(!g.is_empty(), "services xmltv lacks are filled from the air");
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
    assert!(!tuned.contains(&10_847_000), "the covered transponder was tuned: {tuned:?}");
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
    assert_eq!(state.watched.first().map(String::as_str), Some(id.id.as_str()));
    let _ = std::fs::remove_dir_all(d);
}
