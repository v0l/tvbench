#![cfg(feature = "tuner")]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tv_providers::tuner::mpegts::build::*;
use tv_providers::tuner::mpegts::{
    PACKET, PID_NIT, PID_PAT, PID_SDT, Pmt, Polarisation, SectionReader, parse_pmt,
};
use tv_providers::tuner::scan::{Clock, Collect, Outcome, Quiet, Scan, collect_with};
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

const PAT_EVERY_MS: u64 = 100;
const PMT_EVERY_MS: u64 = 100;
const SDT_EVERY_MS: u64 = 2_000;
const NIT_EVERY_MS: u64 = 10_000;
const LOCK_MS: u64 = 1_500;

#[derive(Clone, Default)]
struct VClock(Arc<AtomicU64>);

impl VClock {
    fn ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
}

impl Clock for VClock {
    fn now(&self) -> Duration {
        Duration::from_millis(self.ms())
    }
}

#[derive(Clone)]
struct Tp {
    ts_id: u16,
    services: Vec<(u16, bool, String, u8)>,
}

struct World {
    tps: HashMap<u32, Tp>,
    network: Vec<(u32, u16)>,
    clock: VClock,
    log: Mutex<Vec<(u32, Vec<u16>)>>,
    lock_ms: u64,
    pmt_late_ms: u64,
    add_pids_works: bool,
    nit_every_ms: u64,
    split_sdt: bool,
}

impl World {
    fn nit_section(&self) -> Vec<u8> {
        let ts: Vec<(u16, u16, Vec<u8>)> = self
            .network
            .iter()
            .map(|(f, id)| (*id, 2, satellite_descriptor(*f, 282, 0, false, 22_000)))
            .collect();
        nit(1, "Net", &ts)
    }
}

struct Backend(Arc<World>);

struct Stream {
    w: Arc<World>,
    freq: u32,
    pids: BTreeSet<u16>,
    cursor: u64,
    opened: u64,
    counters: HashMap<u16, u8>,
}

fn pmt_section(sid: u16, scrambled: bool) -> Vec<u8> {
    let pid = 256 + sid;
    pmt(
        sid,
        pid + 1000,
        &[
            (0x1B, pid + 1000, vec![]),
            (0x04, pid + 2000, vec![0x0A, 4, b'e', b'n', b'g', 0]),
        ],
        scrambled,
    )
}

impl Stream {
    fn locked_at(&self) -> Option<u64> {
        self.w
            .tps
            .contains_key(&self.freq)
            .then_some(self.opened + self.w.lock_ms)
    }

    fn period_phase(&self, pid: u16) -> (u64, u64) {
        let salt = (self.freq as u64 / 1000) * 37 + pid as u64 * 11;
        let (period, extra) = match pid {
            PID_PAT => (PAT_EVERY_MS, 0),
            PID_SDT => (SDT_EVERY_MS, 0),
            PID_NIT => (self.w.nit_every_ms, 0),
            _ => (PMT_EVERY_MS, self.w.pmt_late_ms),
        };
        (period, salt % period + extra)
    }

    fn next_at(&self, pid: u16, after: u64) -> Option<u64> {
        let lock = self.locked_at()?;
        let (period, phase) = self.period_phase(pid);
        let first = lock + phase;
        if after < first {
            return Some(first);
        }
        Some(first + ((after - first) / period + 1) * period)
    }

    fn sections_for(&self, pid: u16) -> Vec<Vec<u8>> {
        let tp = &self.w.tps[&self.freq];
        if pid == PID_SDT && self.w.split_sdt && tp.services.len() > 1 {
            let last = tp.services.len() as u8 - 1;
            return tp
                .services
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let d = vec![(s.0, s.1, service_descriptor(s.3, "P", &s.2))];
                    numbered(&sdt(tp.ts_id, 2, &d), i as u8, last)
                })
                .collect();
        }
        vec![self.section_for(pid)]
    }

    fn section_for(&self, pid: u16) -> Vec<u8> {
        let tp = &self.w.tps[&self.freq];
        let programs: Vec<(u16, u16)> = tp.services.iter().map(|s| (s.0, 256 + s.0)).collect();
        match pid {
            PID_PAT => pat(tp.ts_id, 16, &programs),
            PID_NIT => self.w.nit_section(),
            PID_SDT => {
                let svc: Vec<(u16, bool, Vec<u8>)> = tp
                    .services
                    .iter()
                    .map(|s| (s.0, s.1, service_descriptor(s.3, "P", &s.2)))
                    .collect();
                sdt(tp.ts_id, 2, &svc)
            }
            other => {
                let sid = other - 256;
                let scrambled = tp.services.iter().find(|s| s.0 == sid).is_some_and(|s| s.1);
                pmt_section(sid, scrambled)
            }
        }
    }
}

impl TsStream for Stream {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        let target = self.w.clock.ms() + wait.as_millis() as u64;
        let next = self
            .pids
            .iter()
            .filter_map(|p| self.next_at(*p, self.cursor).map(|t| (t, *p)))
            .map(|(t, _)| t)
            .min();
        let Some(at) = next.filter(|t| *t <= target) else {
            self.w.clock.set(target);
            self.cursor = target;
            return Err(TunerError::Timeout);
        };
        self.w.clock.set(at);
        self.cursor = at;
        let due: Vec<u16> = self
            .pids
            .iter()
            .copied()
            .filter(|p| self.next_at(*p, at - 1) == Some(at))
            .collect();
        let mut out = Vec::new();
        for pid in due {
            for section in self.sections_for(pid) {
                let c = self.counters.entry(pid).or_insert(0);
                out.extend(packets(pid, &section, c));
            }
        }
        assert_eq!(out.len() % PACKET, 0);
        Ok(out)
    }

    fn signal(&self) -> Option<Reading> {
        let locked = self
            .locked_at()
            .is_some_and(|t| self.w.clock.ms() >= t);
        Some(Reading {
            locked,
            strength: if locked { 80 } else { 5 },
            quality: if locked { 90 } else { 0 },
        })
    }

    fn add_pids(&mut self, pids: &[u16]) -> bool {
        if !self.w.add_pids_works {
            return false;
        }
        self.w
            .log
            .lock()
            .unwrap()
            .push((self.freq, pids.to_vec()));
        self.pids.extend(pids.iter().copied());
        true
    }
}

impl TunerBackend for Backend {
    fn kind(&self) -> &'static str {
        "fake"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 1)],
        })
    }
    fn open(&self, tune: &Tune, pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        self.0
            .log
            .lock()
            .unwrap()
            .push((tune.freq_khz, pids.to_vec()));
        Ok(Box::new(Stream {
            w: self.0.clone(),
            freq: tune.freq_khz,
            pids: pids.iter().copied().collect(),
            cursor: self.0.clock.ms(),
            opened: self.0.clock.ms(),
            counters: HashMap::new(),
        }))
    }
    fn stream_url(&self, _tune: &Tune, _pids: &[u16]) -> String {
        String::new()
    }
}

fn tp(freq: u32) -> Tune {
    Tune::satellite(freq, Polarisation::Horizontal, 22_000, false)
}

fn world(busy: &[u32], extra_announced: &[u32]) -> Arc<World> {
    let mut tps = HashMap::new();
    let mut network = Vec::new();
    for (i, f) in busy.iter().chain(extra_announced).enumerate() {
        let id = 10 + i as u16;
        let n = 1 + (i % 4) as u16;
        let services = (0..n)
            .map(|k| {
                let sid = id * 10 + k;
                (sid, k == 3, format!("Svc {sid}"), if k == 2 { 0x02 } else { 0x19 })
            })
            .collect();
        tps.insert(*f, Tp { ts_id: id, services });
        network.push((*f, id));
    }
    Arc::new(World {
        tps,
        network,
        clock: VClock::default(),
        log: Mutex::new(Vec::new()),
        lock_ms: LOCK_MS,
        pmt_late_ms: 0,
        add_pids_works: true,
        nit_every_ms: NIT_EVERY_MS,
        split_sdt: false,
    })
}

fn timing() -> Collect {
    Collect::default()
}

fn plan_of(n: u32) -> Vec<Tune> {
    (0..n).map(|i| tp(11_000_000 + i * 100_000)).collect()
}

fn fixture() -> (Arc<World>, Vec<Tune>) {
    let plan = plan_of(40);
    let busy: Vec<u32> = plan
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 3 == 0)
        .map(|(_, t)| t.freq_khz)
        .collect();
    (world(&busy, &[16_000_000, 16_100_000, 16_200_000]), plan)
}

struct Run {
    per_tune_ms: Vec<(u32, u64)>,
    keys: BTreeSet<String>,
    pmts_seen: usize,
}

fn legacy_collect(
    b: &Backend,
    tune: &Tune,
    clock: &VClock,
    timing: &Collect,
) -> Outcome {
    use tv_providers::tuner::mpegts::{parse_nit, parse_pat, parse_sdt, table_id};
    let mut first = b.open(tune, &[0, 16, 17]).unwrap();
    let deadline = clock.ms() + (timing.lock_wait + timing.table_wait).as_millis() as u64;
    let mut reader = SectionReader::new();
    let (mut pat, mut sdt, mut nit) = (None, None, None);
    while clock.ms() < deadline && !(pat.is_some() && sdt.is_some() && nit.is_some()) {
        let left = Duration::from_millis(deadline - clock.ms()).min(Duration::from_millis(500));
        let Ok(chunk) = first.read(left) else { continue };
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
    drop(first);
    let Some(pat) = pat else {
        return Outcome::NoLock;
    };
    let mut pmts: HashMap<u16, Pmt> = HashMap::new();
    let want: HashSet<u16> = pat.programs.iter().map(|(_, p)| *p).collect();
    let mut pids: Vec<u16> = vec![0];
    pids.extend(want.iter().copied());
    let mut second = b.open(tune, &pids).unwrap();
    let end = clock.ms() + timing.table_wait.as_millis() as u64;
    let mut reader = SectionReader::new();
    while clock.ms() < end && pmts.len() < want.len() {
        let left = Duration::from_millis(end - clock.ms()).min(Duration::from_millis(500));
        let Ok(chunk) = second.read(left) else { continue };
        for p in chunk.chunks(PACKET) {
            for (_, s) in reader.push(p) {
                if let Some(m) = parse_pmt(&s) {
                    pmts.insert(m.program, m);
                }
            }
        }
    }
    Outcome::Found(Box::new(tv_providers::tuner::scan::Found {
        pat,
        sdt,
        nit,
        bats: Vec::new(),
        pmts,
        reading: None,
    }))
}

fn drive(w: &Arc<World>, plan: Vec<Tune>, legacy: bool) -> Run {
    let backend = Backend(w.clone());
    let mut scan = Scan::new("p", plan);
    let mut known: HashSet<(u16, u16)> = HashSet::new();
    let mut per = Vec::new();
    let mut pmts_seen = 0;
    let mut steps = 0;
    while let Some(t) = scan.next_tune() {
        steps += 1;
        assert!(steps < 500, "scan does not end");
        known.extend(scan.listed().iter().copied());
        let before = w.clock.ms();
        let o = if legacy {
            legacy_collect(&backend, &t, &w.clock, &timing())
        } else {
            collect_with(&backend, &t, &timing(), &w.clock, &known, &mut Quiet).unwrap()
        };
        if let Outcome::Found(f) = &o {
            pmts_seen += f.pmts.len();
        }
        per.push((t.freq_khz, w.clock.ms() - before));
        scan.record(o);
    }
    Run {
        per_tune_ms: per,
        keys: scan.finish().iter().map(|s| s.key.clone()).collect(),
        pmts_seen,
    }
}

fn total(r: &Run) -> u64 {
    r.per_tune_ms.iter().map(|p| p.1).sum()
}

#[test]
fn an_empty_transponder_costs_about_the_lock_deadline_not_sixteen_seconds() {
    let w = world(&[], &[]);
    let b = Backend(w.clone());
    let o = collect_with(&b, &tp(12_000_000), &timing(), &w.clock, &HashSet::new(), &mut Quiet).unwrap();
    assert_eq!(o, Outcome::NoLock);
    let ms = w.clock.ms();
    let lock = timing().lock_wait.as_millis() as u64;
    assert!(ms >= lock && ms <= lock + 500, "took {ms} ms");
}

#[test]
fn a_busy_transponder_costs_the_lock_time_plus_the_tables_it_needs() {
    let w = world(&[11_000_000], &[]);
    let b = Backend(w.clone());
    let mut known = HashSet::new();
    known.insert((2u16, 10u16));
    let o = collect_with(&b, &tp(11_000_000), &timing(), &w.clock, &known, &mut Quiet).unwrap();
    assert!(matches!(o, Outcome::Found(_)));
    let ms = w.clock.ms();
    assert!(ms <= LOCK_MS + SDT_EVERY_MS + 1_000, "took {ms} ms");
}

#[test]
fn the_first_transponder_waits_for_the_nit_and_the_rest_skip_it() {
    let (w, plan) = fixture();
    let r = drive(&w, plan, false);
    let busy: Vec<u64> = r
        .per_tune_ms
        .iter()
        .filter(|(f, _)| w.tps.contains_key(f))
        .map(|p| p.1)
        .collect();
    assert!(busy[0] > SDT_EVERY_MS + LOCK_MS, "first {}", busy[0]);
    assert!(busy[0] <= LOCK_MS + NIT_EVERY_MS + 1_500, "first {}", busy[0]);
    for ms in &busy[1..] {
        assert!(*ms <= LOCK_MS + SDT_EVERY_MS + 1_500, "later {ms}");
    }
}

#[test]
fn the_new_scan_loses_no_service_the_old_algorithm_found_and_is_much_faster() {
    let (w, plan) = fixture();
    let old = drive(&w, plan.clone(), true);
    let (w2, _) = fixture();
    let new = drive(&w2, plan, false);
    assert!(!old.keys.is_empty());
    assert_eq!(old.keys, new.keys);
    assert_eq!(old.pmts_seen, new.pmts_seen);
    assert!(
        total(&new) * 3 < total(&old),
        "old {} ms new {} ms",
        total(&old),
        total(&new)
    );
}

#[test]
fn a_transponder_is_never_tuned_twice_and_the_pmts_ride_the_same_stream() {
    let (w, plan) = fixture();
    drive(&w, plan, false);
    let log = w.log.lock().unwrap();
    let mut opens: HashMap<u32, usize> = HashMap::new();
    for (f, pids) in log.iter() {
        if pids == &vec![0, 16, 17] {
            *opens.entry(*f).or_default() += 1;
        }
    }
    assert!(opens.values().all(|n| *n == 1), "{opens:?}");
    assert!(log.iter().any(|(_, pids)| pids.contains(&356)));
    assert_eq!(
        log.iter().filter(|(_, p)| p == &vec![0, 16, 17]).count(),
        log.iter()
            .map(|(f, _)| *f)
            .collect::<HashSet<_>>()
            .len()
    );
}

#[test]
fn without_add_pids_the_pmts_come_from_a_second_open_and_nothing_is_lost() {
    let (w, plan) = fixture();
    let with = drive(&w, plan.clone(), false);
    let (fw, _) = fixture();
    let inner = Arc::try_unwrap(fw).ok().unwrap();
    let w2 = Arc::new(World {
        add_pids_works: false,
        ..inner
    });
    let without = drive(&w2, plan, false);
    assert_eq!(with.keys, without.keys);
    assert_eq!(with.pmts_seen, without.pmts_seen);
}

#[test]
fn late_pmts_give_a_service_list_from_the_pat_and_sdt_alone() {
    let (fw, plan) = fixture();
    let inner = Arc::try_unwrap(fw).ok().unwrap();
    let w = Arc::new(World {
        pmt_late_ms: 60_000,
        ..inner
    });
    let r = drive(&w, plan, false);
    let (fw, plan) = fixture();
    let reference = drive(&fw, plan, false);
    assert_eq!(r.keys, reference.keys);
    assert_eq!(r.pmts_seen, 0);
    let longest = r.per_tune_ms.iter().map(|p| p.1).max().unwrap();
    assert!(longest <= LOCK_MS + NIT_EVERY_MS + 5_000, "{longest}");
}

fn scan_virtual(
    id: &str,
    b: &Backend,
    table: Vec<Tune>,
    plan_total: usize,
    fresh: bool,
) -> Result<String, TunerError> {
    let clock = b.0.clock.clone();
    tv_providers::tuner::connector::run_scan_clocked(
        id,
        b,
        "p",
        table,
        plan_total,
        &timing(),
        fresh,
        &move || Box::new(clock.clone()),
    )
}

#[test]
fn the_second_scan_of_a_complete_plan_is_quick_and_a_fresh_one_is_full() {
    use tv_providers::tuner::book::{self, ChannelBook};
    let dir = std::env::temp_dir().join(format!("tvb-quick-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    book::set_dir(Some(dir));
    let (w, plan) = fixture();
    let b = Backend(w.clone());
    let first = scan_virtual("q", &b, plan.clone(), plan.len(), false).unwrap();
    assert!(first.starts_with("Full scan, "), "{first}");
    let full_book = ChannelBook::load(&book::path_for("q"));
    assert!(full_book.progress.complete);
    let carrying: HashSet<u32> = full_book
        .services
        .iter()
        .filter_map(|s| s.tune.as_ref().map(|t| t.freq_khz))
        .collect();
    w.log.lock().unwrap().clear();
    let before = w.clock.ms();
    let second = scan_virtual("q", &b, plan.clone(), plan.len(), false).unwrap();
    assert!(second.starts_with("Quick scan, "), "{second}");
    let tuned: HashSet<u32> = w.log.lock().unwrap().iter().map(|(f, _)| *f).collect();
    assert_eq!(tuned, carrying);
    assert!(tuned.len() < plan.len());
    assert!(w.clock.ms() - before < 60_000);
    let quick_book = ChannelBook::load(&book::path_for("q"));
    assert_eq!(
        quick_book.services.iter().map(|s| &s.key).collect::<BTreeSet<_>>(),
        full_book.services.iter().map(|s| &s.key).collect::<BTreeSet<_>>()
    );
    assert!(quick_book.progress.complete);
    let third = scan_virtual("q", &b, plan.clone(), plan.len(), true).unwrap();
    assert!(third.starts_with("Full scan, "), "{third}");
}

#[test]
fn a_scan_cut_short_of_its_plan_is_never_complete_and_says_how_many_were_tuned() {
    use tv_providers::tuner::book::{self, ChannelBook};
    let dir = std::env::temp_dir().join(format!("tvb-cut-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    book::set_dir(Some(dir));
    let (_, plan) = fixture();
    let cut: Vec<Tune> = plan.iter().take(10).cloned().collect();
    let all: Vec<u32> = cut.iter().map(|t| t.freq_khz).collect();
    let b = Backend(world(&all, &[]));
    let msg = scan_virtual("cut", &b, cut, 40, true).unwrap();
    assert!(msg.contains("10 of 40 transponders tuned"), "{msg}");
    let saved = ChannelBook::load(&book::path_for("cut"));
    assert!(!saved.progress.complete);
    let whole: Vec<Tune> = plan.iter().take(10).cloned().collect();
    let b = Backend(world(&all, &[]));
    let msg = scan_virtual("whole", &b, whole, 10, true).unwrap();
    assert!(!msg.contains("transponders tuned"), "{msg}");
    assert!(ChannelBook::load(&book::path_for("whole")).progress.complete);
}

#[test]
fn an_sdt_in_several_sections_gives_every_service_not_the_first_section_heard() {
    let (fw, plan) = fixture();
    let reference = drive(&fw, plan.clone(), false);
    let (fw, _) = fixture();
    let inner = Arc::try_unwrap(fw).ok().unwrap();
    let w = Arc::new(World {
        split_sdt: true,
        ..inner
    });
    let split = drive(&w, plan, false);
    assert_eq!(split.keys, reference.keys);
}

#[test]
fn the_nit_announced_transponders_are_scanned_first() {
    let (w, plan) = fixture();
    let r = drive(&w, plan.clone(), false);
    let order: Vec<u32> = r.per_tune_ms.iter().map(|p| p.0).collect();
    let announced: HashSet<u32> = w.network.iter().map(|(f, _)| *f).collect();
    let first_empty = order
        .iter()
        .position(|f| !announced.contains(f))
        .unwrap_or(order.len());
    assert!(order[..first_empty].iter().all(|f| announced.contains(f)));
    assert!(first_empty >= announced.len() - 1, "{first_empty}");
}

#[test]
fn known_empty_transponders_are_tried_last_on_a_rescan() {
    let plan = plan_of(6);
    let known: HashSet<u32> = [plan[0].freq_khz, plan[2].freq_khz].into_iter().collect();
    let mut scan = Scan::ordered("p", plan.clone(), &known);
    let mut order = Vec::new();
    while let Some(t) = scan.next_tune() {
        order.push(t.freq_khz);
        scan.record(Outcome::NoLock);
    }
    assert_eq!(order.len(), 6);
    assert!(known.contains(&order[4]) && known.contains(&order[5]));
}

#[test]
fn random_worlds_always_terminate_and_never_tune_a_transponder_twice() {
    let mut seed = 99u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        seed >> 16
    };
    for _ in 0..40 {
        let plan = plan_of(12);
        let busy: Vec<u32> = plan
            .iter()
            .filter(|_| next() % 3 == 0)
            .map(|t| t.freq_khz)
            .collect();
        let w = world(&busy, &[11_050_000, 11_150_000]);
        let r = drive(&w, plan, false);
        let mut seen = HashSet::new();
        for (f, _) in &r.per_tune_ms {
            assert!(seen.insert(*f), "tuned {f} twice");
        }
    }
}
