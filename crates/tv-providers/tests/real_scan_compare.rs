#![cfg(feature = "tuner")]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use tv_providers::tuner::book::ChannelBook;
use tv_providers::tuner::mpegts::{
    PACKET, SectionReader, parse_nit, parse_pat, parse_pmt, parse_sdt, table_id,
};
use tv_providers::tuner::plan::transponders;
use tv_providers::tuner::satip::SatIp;
use tv_providers::tuner::scan::{Collect, Found, Outcome, Quiet, WallClock, collect_with, service_key};
use tv_providers::tuner::{Tune, TunerBackend};

fn address() -> Option<String> {
    std::env::var("TVBENCH_REAL_SATIP").ok()
}

fn idle(satip: &SatIp) -> bool {
    satip
        .frontends()
        .map(|f| f.iter().all(|x| !x.in_use))
        .unwrap_or(false)
}

fn twenty(book_path: &str) -> Vec<Tune> {
    let book: ChannelBook = serde_json::from_str(&std::fs::read_to_string(book_path).unwrap())
        .expect("book json");
    let plan = transponders("astra-28.2e").unwrap();
    book.progress
        .done
        .iter()
        .filter_map(|(f, _)| plan.iter().find(|t| t.freq_khz == *f).cloned())
        .take(20)
        .collect()
}

fn legacy(satip: &SatIp, t: &Tune, lock: Duration, table: Duration) -> Outcome {
    let mut first = match satip.open(t, &[0, 16, 17]) {
        Ok(s) => s,
        Err(_) => return Outcome::NoLock,
    };
    let (mut pat, mut sdt, mut nit) = (None, None, None);
    let mut reader = SectionReader::new();
    let end = Instant::now() + lock + table;
    while Instant::now() < end && !(pat.is_some() && sdt.is_some() && nit.is_some()) {
        let Ok(chunk) = first.read(Duration::from_millis(500)) else {
            continue;
        };
        for p in chunk.chunks(PACKET) {
            for (_, s) in reader.push(p) {
                match table_id(&s) {
                    Some(0) if pat.is_none() => pat = parse_pat(&s),
                    Some(0x42) if sdt.is_none() => sdt = parse_sdt(&s),
                    Some(0x40) if nit.is_none() => nit = parse_nit(&s),
                    _ => {}
                }
            }
        }
    }
    let reading = first.signal();
    drop(first);
    let Some(pat) = pat else {
        return Outcome::NoLock;
    };
    let want: HashSet<u16> = pat.programs.iter().map(|(_, p)| *p).collect();
    let mut pids: Vec<u16> = vec![0];
    pids.extend(want.iter().copied());
    pids.sort_unstable();
    let mut pmts = HashMap::new();
    if let Ok(mut second) = satip.open(t, &pids) {
        let end = Instant::now() + table;
        let mut reader = SectionReader::new();
        while Instant::now() < end && pmts.len() < want.len() {
            let Ok(chunk) = second.read(Duration::from_millis(500)) else {
                continue;
            };
            for p in chunk.chunks(PACKET) {
                for (_, s) in reader.push(p) {
                    if let Some(m) = parse_pmt(&s) {
                        pmts.insert(m.program, m);
                    }
                }
            }
        }
    }
    Outcome::Found(Box::new(Found {
        pat,
        sdt,
        nit,
        bats: Vec::new(),
        pmts,
        reading,
    }))
}

fn stats(label: &str, ms: &mut [u64]) {
    ms.sort_unstable();
    let n = ms.len();
    let mean = ms.iter().sum::<u64>() as f64 / n as f64 / 1000.0;
    let p = |q: f64| ms[((n as f64 * q).ceil() as usize).clamp(1, n) - 1] as f64 / 1000.0;
    println!(
        "{label}: n {n} mean {mean:.2} s p50 {:.2} s p95 {:.2} s max {:.2} s total {:.1} s",
        p(0.5),
        p(0.95),
        ms[n - 1] as f64 / 1000.0,
        ms.iter().sum::<u64>() as f64 / 1000.0
    );
}

#[test]
#[ignore]
fn real_lock_time_distribution() {
    let Some(addr) = address() else { return };
    let satip = SatIp::from_address(&addr).unwrap();
    let book = std::env::var("TVBENCH_BOOK").unwrap();
    let busy: Vec<Tune> = {
        let b: ChannelBook = serde_json::from_str(&std::fs::read_to_string(&book).unwrap()).unwrap();
        let mut seen = HashSet::new();
        b.services
            .iter()
            .filter_map(|s| s.tune.clone())
            .filter(|t| seen.insert(t.freq_khz))
            .take(10)
            .collect()
    };
    let mut first_bytes = Vec::new();
    let mut first_lock = Vec::new();
    for t in &busy {
        assert!(idle(&satip), "frontend in use, stopping");
        let started = Instant::now();
        let mut s = satip.open(t, &[0]).unwrap();
        let (mut got_bytes, mut got_lock) = (None, None);
        while started.elapsed() < Duration::from_secs(10) && (got_bytes.is_none() || got_lock.is_none())
        {
            if s.read(Duration::from_millis(100)).is_ok() && got_bytes.is_none() {
                got_bytes = Some(started.elapsed().as_millis() as u64);
            }
            if got_lock.is_none() && s.signal().is_some_and(|r| r.locked) {
                got_lock = Some(started.elapsed().as_millis() as u64);
            }
        }
        println!("{} kHz first bytes {got_bytes:?} ms, locked reading {got_lock:?} ms", t.freq_khz);
        first_bytes.extend(got_bytes);
        first_lock.extend(got_lock);
        drop(s);
        std::thread::sleep(Duration::from_millis(1500));
    }
    stats("first TS bytes", &mut first_bytes);
    stats("locked reading", &mut first_lock);
}

#[test]
#[ignore]
fn real_twenty_transponders_old_and_new() {
    let Some(addr) = address() else { return };
    let satip = SatIp::from_address(&addr).unwrap();
    let book = std::env::var("TVBENCH_BOOK").unwrap();
    let lock_ms: u64 = std::env::var("TVBENCH_LOCK_MS").unwrap().parse().unwrap();
    let which = std::env::var("TVBENCH_WHICH").unwrap();
    let list = twenty(&book);
    assert_eq!(list.len(), 20);
    let timing = Collect {
        lock_wait: Duration::from_millis(lock_ms),
        table_wait: Duration::from_millis(10_000 - lock_ms),
    };
    let mut known: HashSet<(u16, u16)> = HashSet::new();
    let mut ms = Vec::new();
    let mut keys = BTreeSet::new();
    for t in list {
        assert!(idle(&satip), "frontend in use, stopping");
        let started = Instant::now();
        let outcome = if which == "old" {
            legacy(&satip, &t, timing.lock_wait, timing.table_wait)
        } else {
            collect_with(&satip, &t, &timing, &WallClock::new(), &known, &mut Quiet)
                .unwrap_or(Outcome::NoLock)
        };
        let took = started.elapsed().as_millis() as u64;
        let label = match &outcome {
            Outcome::NoLock => "no lock".to_string(),
            Outcome::Found(f) => format!("{} programs {} pmts", f.pat.programs.len(), f.pmts.len()),
        };
        println!("{} kHz {took} ms {label}", t.freq_khz);
        ms.push(took);
        if let Outcome::Found(f) = &outcome {
            if let Some(n) = &f.nit {
                for tr in &n.transports {
                    known.insert((tr.original_network_id, tr.ts_id));
                }
            }
            if let Some(sdt) = &f.sdt {
                for s in &sdt.services {
                    if f.pat.programs.iter().any(|(p, _)| *p == s.service_id) {
                        keys.insert(service_key(sdt.original_network_id, sdt.ts_id, s.service_id));
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1500));
    }
    stats(&which, &mut ms);
    for k in &keys {
        println!("KEY {k}");
    }
    let b: ChannelBook = serde_json::from_str(&std::fs::read_to_string(&book).unwrap()).unwrap();
    let freqs: HashSet<u32> = twenty(&book).iter().map(|t| t.freq_khz).collect();
    let expected: BTreeSet<String> = b
        .services
        .iter()
        .filter(|s| s.tune.as_ref().is_some_and(|t| freqs.contains(&t.freq_khz)))
        .map(|s| s.key.clone())
        .collect();
    let missing: Vec<&String> = expected.difference(&keys).collect();
    let extra: Vec<&String> = keys.difference(&expected).collect();
    println!("book services on these 20: {} found now: {} missing {missing:?} extra {extra:?}", expected.len(), keys.len());
}
