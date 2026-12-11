#![cfg(feature = "tuner")]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tv_providers::tuner::book;
use tv_providers::tuner::connector::{ScanView, cancel_scan, scan_view, start_scan};
use tv_providers::tuner::mpegts::Polarisation;
use tv_providers::tuner::progress::Phase;
use tv_providers::tuner::scan::Collect;
use tv_providers::tuner::{FrontendCaps, System, TsStream, Tune, TunerBackend, TunerError};

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Slow {
    tune_ms: u64,
}

impl TunerBackend for Slow {
    fn kind(&self) -> &'static str {
        "slow"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 1)],
        })
    }
    fn open(&self, _: &Tune, _: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        std::thread::sleep(Duration::from_millis(self.tune_ms));
        Err(TunerError::NoLock)
    }
    fn stream_url(&self, _: &Tune, _: &[u16]) -> String {
        "http://127.0.0.1:1/".into()
    }
}

fn plan(base_mhz: u32, n: u32) -> Vec<Tune> {
    (0..n)
        .map(|i| {
            Tune::satellite(
                (base_mhz + i * 10) * 1000,
                Polarisation::Vertical,
                22_000,
                false,
            )
        })
        .collect()
}

fn timing() -> Collect {
    Collect {
        lock_wait: Duration::from_millis(50),
        table_wait: Duration::from_millis(50),
    }
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-phases-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    book::set_dir(Some(d.clone()));
    d
}

struct Sample {
    at_ms: u64,
    view: ScanView,
}

fn sample_until_done(started: Instant, max: Duration) -> Vec<Sample> {
    let mut out = Vec::new();
    let deadline = Instant::now() + max;
    loop {
        let view = scan_view();
        let done = !view.running;
        out.push(Sample {
            at_ms: started.elapsed().as_millis() as u64,
            view,
        });
        if done || Instant::now() > deadline {
            return out;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn blank_while_running(samples: &[Sample]) -> (u64, usize, Vec<String>) {
    let mut ms = 0;
    let mut count = 0;
    let mut stretches = Vec::new();
    let mut open: Option<(u64, u32)> = None;
    for w in samples.windows(2) {
        let v = &w[0].view;
        let named = matches!(v.phase, Phase::Starting | Phase::Waiting | Phase::Stopping);
        let blank = v.running && v.board.current.is_none() && !named;
        if blank {
            ms += w[1].at_ms - w[0].at_ms;
            count += 1;
            open.get_or_insert((w[0].at_ms, v.done));
        } else if let Some((from, done)) = open.take() {
            stretches.push(format!("{from}..{} ms after {done} done", w[0].at_ms));
        }
    }
    if let Some((from, done)) = open {
        stretches.push(format!("{from}.. ms after {done} done"));
    }
    (ms, count, stretches)
}

#[test]
fn the_sampled_scan_never_shows_no_transponder_while_the_thread_tunes() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("timeline");
    let started = Instant::now();
    assert!(
        start_scan(
            "phases".into(),
            Arc::new(Slow { tune_ms: 120 }),
            "plan".into(),
            plan(10_700, 5),
            timing(),
            true,
        )
        .is_ok()
    );
    let samples = sample_until_done(started, Duration::from_secs(20));
    let (ms, count, stretches) = blank_while_running(&samples);
    let mut phases: Vec<(Phase, u64)> = Vec::new();
    for w in samples.windows(2) {
        let p = w[0].view.phase;
        let dt = w[1].at_ms - w[0].at_ms;
        match phases.last_mut() {
            Some((q, t)) if *q == p => *t += dt,
            _ => phases.push((p, dt)),
        }
    }
    println!("phase timeline: {phases:?}");
    let last = &samples.last().unwrap().view;
    assert_eq!(last.phase, Phase::Finished, "{last:?}");
    assert!(
        samples.iter().all(|s| s.view.phase != Phase::Idle),
        "a running scan read as idle"
    );
    assert!(
        samples
            .iter()
            .filter(|s| s.view.phase == Phase::Between)
            .all(|s| s.view.board.current.is_some()),
        "between transponders the last one must stay on screen"
    );
    println!(
        "{} samples over {} ms, no current transponder while running: {ms} ms in {count} samples, {}",
        samples.len(),
        samples.last().map(|s| s.at_ms).unwrap_or(0),
        stretches.join(", ")
    );
    assert_eq!(
        ms,
        0,
        "the scan showed no transponder while running: {}",
        stretches.join(", ")
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_second_scan_started_while_one_runs_cannot_write_into_the_first() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("overlap");
    let first = plan(10_700, 4);
    let first_freqs: Vec<u32> = first.iter().map(|t| t.freq_khz).collect();
    let mut foreign = Vec::new();
    let Ok(first_ctl) = start_scan(
        "first".into(),
        Arc::new(Slow { tune_ms: 80 }),
        "plan".into(),
        first,
        timing(),
        true,
    ) else {
        panic!("nothing else runs");
    };
    while scan_view().done < 1 {
        std::thread::sleep(Duration::from_millis(2));
    }
    let second = start_scan(
        "second".into(),
        Arc::new(Slow { tune_ms: 80 }),
        "plan".into(),
        plan(12_100, 4),
        timing(),
        true,
    );
    match &second {
        Err(running) => assert_eq!(running.generation, first_ctl.generation),
        Ok(_) => foreign.push(0),
    }
    let stop = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !stop.load(Ordering::SeqCst) && Instant::now() < deadline {
        let v = scan_view();
        for f in v
            .board
            .current
            .iter()
            .map(|c| c.freq_khz)
            .chain(v.board.rows.iter().map(|r| r.freq_khz))
        {
            if !first_freqs.contains(&f) && !foreign.contains(&f) {
                foreign.push(f);
            }
        }
        if !v.running {
            stop.store(true, Ordering::SeqCst);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    cancel_scan();
    assert!(
        foreign.is_empty(),
        "the first scan's board showed {foreign:?} from the second scan"
    );
    assert_eq!(scan_view().phase, Phase::Finished);
    assert_eq!(scan_view().done, 4);
    let _ = std::fs::remove_dir_all(d);
}
