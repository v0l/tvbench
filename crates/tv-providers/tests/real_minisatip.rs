#![cfg(feature = "tuner")]

use std::collections::BTreeSet;
use std::io::Write;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use tv_core::provider::*;
use tv_providers::tuner::book::{self, ChannelBook};
use tv_providers::tuner::connector::{control, run_scan_limited, run_scan_with};
use tv_providers::tuner::guide::GuideBuilder;
use tv_providers::tuner::mpegts::{
    PACKET, Polarisation, SectionReader, parse_nit, parse_pat, parse_sdt, service_kind, table_id,
};
use tv_providers::tuner::plan::transponders;
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::satip::SatIp;
use tv_providers::tuner::scan::Collect;
use tv_providers::tuner::{Tune, TunerBackend};

fn address() -> Option<String> {
    std::env::var("TVBENCH_REAL_SATIP").ok()
}

fn pol_of(s: &str) -> Polarisation {
    match s {
        "v" => Polarisation::Vertical,
        _ => Polarisation::Horizontal,
    }
}

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

struct Capture {
    raw: Vec<u8>,
    reading: Option<tv_providers::tuner::Reading>,
}

fn tune_once(satip: &SatIp, t: &Tune, pids: &[u16], secs: u64) -> Option<Capture> {
    println!("tuning {}", satip.stream_url(t, pids));
    let mut s = match satip.open(t, pids) {
        Ok(s) => s,
        Err(e) => {
            println!("open failed: {e}");
            return None;
        }
    };
    let mut reader = SectionReader::new();
    let mut raw = Vec::new();
    let mut names = BTreeSet::new();
    let mut nit_seen = false;
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        let Ok(chunk) = s.read(Duration::from_millis(500)) else {
            continue;
        };
        raw.extend_from_slice(&chunk);
        for p in chunk.chunks(PACKET) {
            for (_, sec) in reader.push(p) {
                match table_id(&sec) {
                    Some(0x00) => {
                        if let Some(p) = parse_pat(&sec) {
                            println!("PAT ts {} programs {}", p.ts_id, p.programs.len());
                        }
                    }
                    Some(0x42) => {
                        if let Some(d) = parse_sdt(&sec) {
                            for sv in d.services {
                                names.insert(format!(
                                    "{} (sid {}) {:?} scrambled {}",
                                    sv.name,
                                    sv.service_id,
                                    service_kind(sv.service_type),
                                    sv.scrambled
                                ));
                            }
                        }
                    }
                    Some(0x40) if !nit_seen => {
                        if let Some(n) = parse_nit(&sec) {
                            nit_seen = true;
                            println!("NIT {} transports {}", n.name, n.transports.len());
                            for tr in n.transports {
                                println!("  NIT ts {} {:?}", tr.ts_id, tr.delivery);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let reading = s.signal();
    println!("reading {reading:?}, {} bytes", raw.len());
    for n in &names {
        println!("SDT {n}");
    }
    drop(s);
    std::thread::sleep(Duration::from_secs(1));
    Some(Capture { raw, reading })
}

#[test]
#[ignore]
fn real_minisatip_user_url_then_vertical() {
    let Some(address) = address() else { return };
    let satip = SatIp::from_address(&address).unwrap();
    let pids = [0u16, 16, 17, 18, 20];
    let mut h = Tune::satellite(10_847_000, Polarisation::Horizontal, 23_000, true);
    h.fec = "3/4".into();
    let mut v = Tune::satellite(10_847_000, Polarisation::Vertical, 23_000, true);
    if let Ok(f) = std::env::var("TVBENCH_FEC") {
        v.fec = f;
    }
    println!("--- user url H fec 34");
    let a = tune_once(&satip, &h, &pids, 10);
    println!(
        "H result {:?}",
        a.as_ref().map(|c| (c.raw.len(), c.reading))
    );
    std::thread::sleep(Duration::from_secs(30));
    println!("--- V");
    let b = tune_once(&satip, &v, &pids, 10);
    println!(
        "V result {:?}",
        b.as_ref().map(|c| (c.raw.len(), c.reading))
    );
}

#[test]
#[ignore]
fn real_minisatip_one_transponder() {
    let Some(address) = address() else { return };
    let satip = SatIp::from_address(&address).unwrap();
    let mhz: u32 = env_or("TVBENCH_FREQ", "10773").parse().unwrap();
    let pol = pol_of(&env_or("TVBENCH_POL", "v"));
    let sr: u32 = env_or("TVBENCH_SR", "23000").parse().unwrap();
    let dvbs2 = env_or("TVBENCH_SYS", "dvbs2") == "dvbs2";
    let mut t = Tune::satellite(mhz * 1000, pol, sr, dvbs2);
    if let Ok(f) = std::env::var("TVBENCH_FEC") {
        t.fec = f;
    }
    let pids = [0u16, 16, 17, 18, 20];
    let c = tune_once(&satip, &t, &pids, 8);
    println!(
        "RESULT {mhz} {:?} {:?}",
        pol,
        c.map(|c| (c.raw.len(), c.reading))
    );
    if let Ok(path) = std::env::var("TVBENCH_CAPTURE") {
        let _ = path;
    }
}

#[test]
#[ignore]
fn real_minisatip_capture() {
    let Some(address) = address() else { return };
    let satip = SatIp::from_address(&address).unwrap();
    let t = Tune::satellite(10_847_000, Polarisation::Vertical, 23_000, true);
    let pids = [0u16, 16, 17, 18, 20];
    let c = tune_once(&satip, &t, &pids, 15).unwrap();
    println!("captured {} bytes", c.raw.len());
    if let Ok(path) = std::env::var("TVBENCH_CAPTURE") {
        std::fs::File::create(path)
            .unwrap()
            .write_all(&c.raw)
            .unwrap();
    }
}

struct WaitIdle(SatIp);

impl TunerBackend for WaitIdle {
    fn kind(&self) -> &'static str {
        "satip"
    }
    fn describe(
        &self,
    ) -> Result<tv_providers::tuner::FrontendCaps, tv_providers::tuner::TunerError> {
        self.0.describe()
    }
    fn open(
        &self,
        tune: &Tune,
        pids: &[u16],
    ) -> Result<Box<dyn tv_providers::tuner::TsStream>, tv_providers::tuner::TunerError> {
        let mut waited = 0;
        loop {
            let free = self
                .0
                .frontends()
                .map(|f| {
                    f.iter()
                        .all(|x| !x.in_use || x.freq_khz / 1000 == tune.freq_khz / 1000)
                })
                .unwrap_or(false);
            if free {
                break;
            }
            waited += 1;
            assert!(waited < 720, "frontend busy for an hour");
            std::thread::sleep(Duration::from_secs(5));
        }
        self.0.open(tune, pids)
    }
    fn stream_url(&self, tune: &Tune, pids: &[u16]) -> String {
        self.0.stream_url(tune, pids)
    }
}

#[test]
#[ignore]
fn real_minisatip_full_scan() {
    let Some(address) = address() else { return };
    let dir = std::path::PathBuf::from(env_or(
        "TVBENCH_SCAN_DIR",
        "/mnt/data/tmp/tvbench-full-scan",
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir));
    let satip = WaitIdle(SatIp::from_address(&address).unwrap());
    let limit: usize = env_or("TVBENCH_SCAN_LIMIT", "300").parse().unwrap();
    let all = transponders("astra-28.2e").unwrap();
    let total = all.len();
    let before: Vec<u32> = std::env::var("TVBENCH_BOOK")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<ChannelBook>(&t).ok())
        .map(|b| b.progress.done.iter().map(|d| d.0).collect())
        .unwrap_or_default();
    let near = |t: &Tune| before.iter().any(|f| f.abs_diff(t.freq_khz) <= 2000);
    let (seen, fresh): (Vec<Tune>, Vec<Tune>) = all.into_iter().partition(near);
    let table: Vec<Tune> = fresh.into_iter().chain(seen).take(limit).collect();
    println!("tuning {} of {total}", table.len());
    let timing = Collect::default();
    let r = run_scan_limited("real", &satip, "astra-28.2e", table, total, &timing, true);
    println!("{r:?}");
    let b = ChannelBook::load(&book::path_for("real"));
    println!(
        "complete {} done {}",
        b.progress.complete,
        b.progress.done.len()
    );
    for s in &b.services {
        println!(
            "SVC {} | {:?} | scrambled {} | {} MHz",
            s.name,
            s.kind,
            s.scrambled,
            s.tune.as_ref().map(|t| t.freq_khz / 1000).unwrap_or(0)
        );
    }
}

#[test]
#[ignore]
fn real_minisatip_scan_cancel_and_resume() {
    let Some(address) = address() else { return };
    let dir = std::env::temp_dir().join("tvbench-real-scan");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir));
    let satip = SatIp::from_address(&address).unwrap();
    let limit: usize = env_or("TVBENCH_SCAN_LIMIT", "1000").parse().unwrap();
    let cancel_after: u32 = env_or("TVBENCH_CANCEL_AFTER", "3").parse().unwrap();
    let table: Vec<Tune> = transponders("astra-28.2e")
        .unwrap()
        .into_iter()
        .take(limit)
        .collect();
    let timing = Collect {
        lock_wait: Duration::from_secs(4),
        table_wait: Duration::from_secs(10),
    };
    let started = Instant::now();
    let watcher = std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let ctl = control();
            if ctl.done.load(Ordering::SeqCst) >= cancel_after {
                ctl.stop();
                return;
            }
            if !ctl.running() && ctl.done.load(Ordering::SeqCst) > 0 {
                return;
            }
        }
    });
    let total = transponders("astra-28.2e").unwrap().len();
    let first = run_scan_limited(
        "real",
        &satip,
        "astra-28.2e",
        table.clone(),
        total,
        &timing,
        true,
    );
    let _ = watcher.join();
    println!("first run {first:?} after {:?}", started.elapsed());
    let b = ChannelBook::load(&book::path_for("real"));
    println!(
        "after cancel: done {} queued {} services {}",
        b.progress.done.len(),
        b.progress.queued.len(),
        b.services.len()
    );
    for (f, l) in &b.progress.done {
        println!("  {f} {l}");
    }
    let resumed = Instant::now();
    let second = run_scan_with("real", &satip, "astra-28.2e", table, &timing, false);
    println!("resumed {second:?} after {:?}", resumed.elapsed());
    let b = ChannelBook::load(&book::path_for("real"));
    let done = b.progress.done.len();
    println!(
        "done {done} transponders in {:?}, average {:?}",
        started.elapsed(),
        started.elapsed() / done.max(1) as u32
    );
    for (f, l) in &b.progress.done {
        println!("  {f} {l}");
    }
    let enc = b.services.iter().filter(|s| s.scrambled).count();
    let bbc = b
        .services
        .iter()
        .filter(|s| s.name.to_lowercase().contains("bbc"))
        .count();
    println!(
        "channels {} encrypted {} bbc {} playable {}",
        b.services.len(),
        enc,
        bbc,
        b.playable().count()
    );
    for s in b.services.iter().take(20) {
        println!(
            "  {} {} {:?} scrambled {} {} MHz",
            s.number,
            s.name,
            s.kind,
            s.scrambled,
            s.tune.as_ref().map(|t| t.freq_khz / 1000).unwrap_or(0)
        );
    }
}

#[test]
#[ignore]
fn real_minisatip_scan_into_a_copied_library() {
    let Some(address) = address() else { return };
    let dir = std::path::PathBuf::from(env_or("TVBENCH_SCAN_DIR", "/tmp/tvbench-copied-library"));
    book::set_dir(Some(dir));
    let satip = SatIp::from_address(&address).unwrap();
    let limit: usize = env_or("TVBENCH_SCAN_LIMIT", "1").parse().unwrap();
    let from: u32 = env_or("TVBENCH_FROM_MHZ", "0").parse().unwrap();
    let table: Vec<Tune> = transponders("astra-28.2e")
        .unwrap()
        .into_iter()
        .filter(|t| t.freq_khz >= from * 1000)
        .take(limit)
        .collect();
    for t in &table {
        println!("request {}", satip.stream_url(t, &[0, 16, 17]));
    }
    let r = run_scan_with(
        "sat",
        &satip,
        "astra-28.2e",
        table,
        &Collect::default(),
        true,
    );
    println!("result {r:?}");
    if let Err(e) = &r {
        println!("shown {}", e.plain());
        println!("detail {:?}", e.technical());
    }
}

#[test]
#[ignore]
fn real_minisatip_signal_frontends_and_guide() {
    let Some(address) = address() else { return };
    let satip = SatIp::from_address(&address).unwrap();
    let t = Tune::satellite(10_847_000, Polarisation::Vertical, 23_000, true);
    let mut builder = GuideBuilder::new(&["eng"]);
    let rows = {
        let backend: std::sync::Arc<dyn TunerBackend> =
            std::sync::Arc::new(SatIp::from_address(&address).unwrap());
        let stream_hold = std::thread::spawn({
            let a = address.clone();
            move || {
                let s = SatIp::from_address(&a).unwrap();
                let t = Tune::satellite(10_847_000, Polarisation::Vertical, 23_000, true);
                tv_providers::tuner::guide::listen(
                    &s,
                    &t,
                    Duration::from_secs(25),
                    &mut GuideBuilder::new(&["eng"]),
                    &tv_providers::tuner::scan::WallClock::new(),
                )
            }
        });
        std::thread::sleep(Duration::from_secs(6));
        let provider = Tuner::new("real", "real", backend);
        let ctx = Ctx::new(1);
        let rows = pollster::block_on(provider.frontends(&ctx));
        println!("Provider::frontends {rows:?}");
        let _ = stream_hold.join();
        rows
    };
    let _ = rows;
    println!("guide listening");
    tv_providers::tuner::guide::listen(
        &satip,
        &t,
        Duration::from_secs(30),
        &mut builder,
        &tv_providers::tuner::scan::WallClock::new(),
    )
    .unwrap();
    let now = builder.utc_now;
    let entries = builder.finish();
    println!("utc_now {now:?}, {} events", entries.len());
    let mut sids: Vec<u16> = entries.iter().map(|e| e.service_id).collect();
    sids.sort_unstable();
    sids.dedup();
    println!("services with events {sids:?}");
    for e in entries
        .iter()
        .filter(|e| Some(e.service_id) == sids.first().copied())
        .take(6)
    {
        println!("  {} {} {} {}", e.service_id, e.start, e.end, e.title);
    }
}

#[test]
#[ignore]
fn real_minisatip_guide_listen_time_per_transponder() {
    let Some(address) = address() else { return };
    let satip = SatIp::from_address(&address).unwrap();
    let allowance = Duration::from_secs(env_or("TVBENCH_GUIDE_WAIT", "12").parse().unwrap());
    let limit: usize = env_or("TVBENCH_SCAN_LIMIT", "6").parse().unwrap();
    let mut total = Duration::ZERO;
    let mut tried = 0u32;
    for t in transponders("astra-28.2e").unwrap().into_iter().take(limit) {
        let mut builder = GuideBuilder::new(&["eng"]);
        let started = Instant::now();
        let outcome = tv_providers::tuner::guide::listen(
            &satip,
            &t,
            allowance,
            &mut builder,
            &tv_providers::tuner::scan::WallClock::new(),
        );
        let took = started.elapsed();
        total += took;
        tried += 1;
        println!(
            "{} kHz {:?}: {} ms of {} ms, {} programmes, {:?}",
            t.freq_khz,
            t.pol,
            took.as_millis(),
            allowance.as_millis(),
            builder.len(),
            outcome.map(|_| "ok")
        );
    }
    println!(
        "{tried} transponders in {} ms, {} ms at the full allowance",
        total.as_millis(),
        allowance.as_millis() * u128::from(tried)
    );
}
