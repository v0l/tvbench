use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use super::book::{Kind, Progress, Service};
use super::progress::FoundService;
use super::mpegts::{
    self, Delivery, Nit, Pat, Pmt, Polarisation, Sdt, SectionReader, parse_nit, parse_pat,
    parse_pmt, parse_sdt, service_kind,
};
use super::{System, TsStream, Tune, TunerBackend, TunerError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub pat: Pat,
    pub sdt: Option<Sdt>,
    pub nit: Option<Nit>,
    pub pmts: HashMap<u16, Pmt>,
    pub reading: Option<super::Reading>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    NoLock,
    Found(Box<Found>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Tuning,
    Done,
    Cancelled,
}

fn tune_key(t: &Tune) -> (u32, Option<Polarisation>) {
    (t.freq_khz, t.pol)
}

pub struct Scan {
    plan: String,
    queue: VecDeque<Tune>,
    visited: HashSet<(u32, Option<Polarisation>)>,
    current: Option<Tune>,
    services: Vec<Service>,
    seen: HashSet<String>,
    lcn: HashMap<String, u16>,
    done: Vec<(u32, String)>,
    total: usize,
    phase: Phase,
}

impl Scan {
    pub fn new(plan: &str, transponders: Vec<Tune>) -> Scan {
        let mut s = Scan {
            plan: plan.to_string(),
            queue: VecDeque::new(),
            visited: HashSet::new(),
            current: None,
            services: Vec::new(),
            seen: HashSet::new(),
            lcn: HashMap::new(),
            done: Vec::new(),
            total: 0,
            phase: Phase::Idle,
        };
        for t in transponders {
            s.enqueue(t);
        }
        s.total = s.queue.len();
        s
    }

    pub fn resume(plan: &str, progress: &Progress, services: Vec<Service>) -> Option<Scan> {
        if progress.plan != plan || progress.complete || progress.queued.is_empty() {
            return None;
        }
        let mut s = Scan::new(plan, progress.queued.clone());
        s.done = progress.done.clone();
        s.total = s.queue.len() + s.done.len();
        for d in &progress.done {
            s.visited.insert((d.0, None));
        }
        for svc in services {
            s.seen.insert(svc.key.clone());
            s.services.push(svc);
        }
        Some(s)
    }

    fn enqueue(&mut self, t: Tune) -> bool {
        if !self.visited.insert(tune_key(&t)) {
            return false;
        }
        self.queue.push_back(t);
        true
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn next_tune(&mut self) -> Option<Tune> {
        if self.phase == Phase::Cancelled {
            return None;
        }
        match self.queue.pop_front() {
            Some(t) => {
                self.current = Some(t.clone());
                self.phase = Phase::Tuning;
                Some(t)
            }
            None => {
                self.current = None;
                self.phase = Phase::Done;
                None
            }
        }
    }

    pub fn record(&mut self, outcome: Outcome) -> usize {
        let Some(t) = self.current.take() else {
            return 0;
        };
        let mut added = 0;
        let label = match outcome {
            Outcome::NoLock => "no signal".to_string(),
            Outcome::Found(f) => {
                let reading = f.reading;
                let n = self.absorb(&t, *f);
                added = n;
                match reading {
                    Some(r) => format!("{n} new services, quality {}%", r.quality),
                    None => format!("{n} new services"),
                }
            }
        };
        self.done.push((t.freq_khz, label));
        added
    }

    fn absorb(&mut self, tune: &Tune, f: Found) -> usize {
        let mut added = 0;
        if let Some(nit) = &f.nit {
            for tr in &nit.transports {
                for (sid, lcn) in &tr.lcn {
                    self.lcn.insert(
                        service_key(nit_onid(tr.original_network_id), tr.ts_id, *sid),
                        *lcn,
                    );
                }
                if let Some(next) = tune_from_delivery(tune, tr.delivery) {
                    self.enqueue(next);
                }
            }
        }
        let Some(sdt) = &f.sdt else {
            return 0;
        };
        for svc in &sdt.services {
            let Some(kind) = Option::<Kind>::from(service_kind(svc.service_type)) else {
                continue;
            };
            if !f.pat.programs.iter().any(|(p, _)| *p == svc.service_id) {
                continue;
            }
            let key = service_key(sdt.original_network_id, sdt.ts_id, svc.service_id);
            if !self.seen.insert(key.clone()) {
                continue;
            }
            let pmt_pid = f
                .pat
                .programs
                .iter()
                .find(|(p, _)| *p == svc.service_id)
                .map(|(_, pid)| *pid);
            let pmt = f.pmts.get(&svc.service_id);
            let scrambled = svc.scrambled || pmt.is_some_and(|p| p.scrambled);
            let mut pids = vec![0u16, 17, 18];
            if let Some(pid) = pmt_pid {
                pids.push(pid);
            }
            if let Some(p) = pmt {
                pids.push(p.pcr_pid);
                pids.extend(p.streams.iter().map(|s| s.pid));
            }
            pids.sort_unstable();
            pids.dedup();
            let name = if svc.name.is_empty() {
                format!("Service {}", svc.service_id)
            } else {
                svc.name.clone()
            };
            self.services.push(Service {
                key,
                name,
                number: 0,
                kind,
                scrambled,
                service_id: svc.service_id,
                tune: Some(tune.clone()),
                pids,
                url: None,
            });
            added += 1;
        }
        added
    }

    pub fn cancel(&mut self) -> Progress {
        if let Some(t) = self.current.take() {
            self.queue.push_front(t);
        }
        self.phase = Phase::Cancelled;
        self.progress()
    }

    pub fn progress(&self) -> Progress {
        Progress {
            plan: self.plan.clone(),
            done: self.done.clone(),
            queued: self.queue.iter().cloned().collect(),
            complete: self.phase == Phase::Done,
        }
    }

    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            return 1.0;
        }
        (self.done.len() as f32 / self.total.max(self.done.len()) as f32).min(1.0)
    }

    pub fn found(&self) -> usize {
        self.services.len()
    }

    pub fn remaining(&self) -> usize {
        self.queue.len()
    }

    pub fn finish(&self) -> Vec<Service> {
        let mut out = self.services.clone();
        let mut taken: HashSet<u32> = HashSet::new();
        for s in out.iter_mut() {
            if let Some(n) = self.lcn.get(&s.key)
                && taken.insert(*n as u32)
            {
                s.number = *n as u32;
            }
        }
        let mut next = 1u32;
        for s in out.iter_mut().filter(|s| s.number == 0) {
            while taken.contains(&next) {
                next += 1;
            }
            s.number = next;
            taken.insert(next);
        }
        out.sort_by_key(|s| (s.number, s.name.clone()));
        out
    }
}

fn nit_onid(onid: u16) -> u16 {
    onid
}

pub fn service_key(onid: u16, tsid: u16, sid: u16) -> String {
    format!("{onid:04x}-{tsid:04x}-{sid:04x}")
}

fn tune_from_delivery(base: &Tune, d: Option<Delivery>) -> Option<Tune> {
    match d? {
        Delivery::Satellite {
            freq_khz,
            pol,
            dvbs2,
            symbol_rate,
            ..
        } if matches!(base.system, System::DvbS | System::DvbS2) => {
            let mut t = Tune::satellite(freq_khz, pol, symbol_rate, dvbs2);
            t.source = base.source;
            Some(t)
        }
        Delivery::Terrestrial {
            freq_khz,
            bandwidth_khz,
            dvbt2,
        } if matches!(base.system, System::DvbT | System::DvbT2) => {
            Some(Tune::terrestrial(freq_khz, bandwidth_khz, dvbt2))
        }
        Delivery::Cable {
            freq_khz,
            symbol_rate,
            ..
        } if base.system == System::DvbC => {
            Some(Tune::cable(freq_khz, symbol_rate, &base.modulation))
        }
        _ => None,
    }
}

pub struct Collect {
    pub lock_wait: Duration,
    pub table_wait: Duration,
}

impl Default for Collect {
    fn default() -> Collect {
        Collect {
            lock_wait: Duration::from_secs(4),
            table_wait: Duration::from_secs(12),
        }
    }
}

pub trait Watch {
    fn signal(&mut self, reading: Option<super::Reading>);
    fn services(&mut self, list: Vec<FoundService>);
}

struct Quiet;

impl Watch for Quiet {
    fn signal(&mut self, _: Option<super::Reading>) {}
    fn services(&mut self, _: Vec<FoundService>) {}
}

enum Event<'a> {
    Section(&'a [u8]),
    Tick(Option<super::Reading>),
}

fn read_until(
    stream: &mut dyn TsStream,
    wait: Duration,
    mut on_event: impl FnMut(Event) -> bool,
) -> Result<bool, TunerError> {
    let mut reader = SectionReader::new();
    let deadline = Instant::now() + wait;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let read = stream.read(left.min(Duration::from_millis(500)));
        if on_event(Event::Tick(stream.signal())) {
            return Ok(true);
        }
        let chunk = match read {
            Ok(c) => c,
            Err(TunerError::Timeout) => continue,
            Err(e) => return Err(e),
        };
        for packet in chunk.chunks(mpegts::PACKET) {
            for (_, section) in reader.push(packet) {
                if on_event(Event::Section(&section)) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn is_hd(service_type: u8) -> bool {
    matches!(
        service_type,
        0x11 | 0x19 | 0x1A | 0x1B | 0x1C | 0x1F | 0x20 | 0x21 | 0x22
    )
}

fn live_services(
    tune: &Tune,
    pat: &Pat,
    sdt: &Sdt,
    pmts: &HashMap<u16, Pmt>,
) -> Vec<FoundService> {
    let mut out = Vec::new();
    for svc in &sdt.services {
        let Some(kind) = Option::<Kind>::from(service_kind(svc.service_type)) else {
            continue;
        };
        let Some((_, pmt_pid)) = pat.programs.iter().find(|(p, _)| *p == svc.service_id) else {
            continue;
        };
        let pmt = pmts.get(&svc.service_id);
        let mut pids = vec![0u16, 17, 18, *pmt_pid];
        if let Some(p) = pmt {
            pids.push(p.pcr_pid);
            pids.extend(p.streams.iter().map(|s| s.pid));
        }
        pids.sort_unstable();
        pids.dedup();
        out.push(FoundService {
            key: service_key(sdt.original_network_id, sdt.ts_id, svc.service_id),
            name: if svc.name.is_empty() {
                format!("Service {}", svc.service_id)
            } else {
                svc.name.clone()
            },
            number: 0,
            kind,
            encrypted: svc.scrambled || pmt.is_some_and(|p| p.scrambled),
            hd: is_hd(svc.service_type),
            freq_khz: tune.freq_khz,
            service_id: svc.service_id,
            pids,
        });
    }
    out
}

pub fn collect(
    backend: &dyn TunerBackend,
    tune: &Tune,
    timing: &Collect,
) -> Result<Outcome, TunerError> {
    collect_watched(backend, tune, timing, &mut Quiet)
}

pub fn collect_watched(
    backend: &dyn TunerBackend,
    tune: &Tune,
    timing: &Collect,
    watch: &mut dyn Watch,
) -> Result<Outcome, TunerError> {
    let mut first = match backend.open(tune, &[0, 16, 17]) {
        Ok(s) => s,
        Err(TunerError::NoLock) => return Ok(Outcome::NoLock),
        Err(e) => return Err(e),
    };
    watch.signal(first.signal());
    let mut pat: Option<Pat> = None;
    let mut sdt: Option<Sdt> = None;
    let mut nit: Option<Nit> = None;
    let mut listed = false;
    read_until(first.as_mut(), timing.lock_wait + timing.table_wait, |e| {
        match e {
            Event::Tick(reading) => {
                watch.signal(reading);
                if !listed && let (Some(p), Some(s)) = (&pat, &sdt) {
                    listed = true;
                    watch.services(live_services(tune, p, s, &HashMap::new()));
                }
                false
            }
            Event::Section(s) => {
                match mpegts::table_id(s) {
                    Some(mpegts::TABLE_PAT) if pat.is_none() => pat = parse_pat(s),
                    Some(mpegts::TABLE_SDT_ACTUAL) if sdt.is_none() => sdt = parse_sdt(s),
                    Some(mpegts::TABLE_NIT_ACTUAL) if nit.is_none() => nit = parse_nit(s),
                    _ => {}
                }
                pat.is_some() && sdt.is_some() && nit.is_some()
            }
        }
    })?;
    let reading = first.signal();
    watch.signal(reading);
    drop(first);
    let Some(pat) = pat else {
        return Ok(Outcome::NoLock);
    };
    if let Some(s) = &sdt {
        watch.services(live_services(tune, &pat, s, &HashMap::new()));
    }
    let mut pmts: HashMap<u16, Pmt> = HashMap::new();
    let pmt_pids: HashMap<u16, u16> = pat.programs.iter().map(|(p, pid)| (*pid, *p)).collect();
    if !pmt_pids.is_empty() {
        let mut pids: Vec<u16> = vec![0];
        pids.extend(pmt_pids.keys().copied());
        pids.sort_unstable();
        pids.dedup();
        let mut second = backend.open(tune, &pids)?;
        read_until(second.as_mut(), timing.table_wait, |e| match e {
            Event::Tick(reading) => {
                watch.signal(reading);
                false
            }
            Event::Section(s) => {
                if let Some(p) = parse_pmt(s) {
                    pmts.insert(p.program, p);
                }
                pmts.len() >= pmt_pids.len()
            }
        })?;
        if let Some(s) = &sdt {
            watch.services(live_services(tune, &pat, s, &pmts));
        }
    }
    Ok(Outcome::Found(Box::new(Found {
        pat,
        sdt,
        nit,
        pmts,
        reading,
    })))
}

#[cfg(test)]
mod tests {
    use super::super::mpegts::build::*;
    use super::*;

    fn tp(freq: u32) -> Tune {
        Tune::satellite(freq, Polarisation::Horizontal, 22_000, false)
    }

    fn found(ts: u16, services: &[(u16, bool, &str, u8)], lcn: bool) -> Outcome {
        let programs: Vec<(u16, u16)> = services.iter().map(|s| (s.0, 256 + s.0)).collect();
        let pat = parse_pat(&pat(ts, 16, &programs)).unwrap();
        let svc: Vec<(u16, bool, Vec<u8>)> = services
            .iter()
            .map(|s| (s.0, s.1, service_descriptor(s.3, "P", s.2)))
            .collect();
        let sdt = parse_sdt(&sdt(ts, 2, &svc)).unwrap();
        let nit = lcn.then(|| {
            let mut d = satellite_descriptor(11_000_000, 282, 0, false, 22_000);
            d.extend(lcn_descriptor(&[(services[0].0, 7)]));
            parse_nit(&nit(1, "N", &[(ts, 2, d)])).unwrap()
        });
        Outcome::Found(Box::new(Found {
            pat,
            sdt: Some(sdt),
            nit,
            pmts: HashMap::new(),
            reading: None,
        }))
    }

    fn run(scan: &mut Scan, outcomes: &mut dyn FnMut(&Tune) -> Outcome) -> usize {
        let mut steps = 0;
        while let Some(t) = scan.next_tune() {
            steps += 1;
            assert!(steps < 1000, "scan does not end");
            let o = outcomes(&t);
            scan.record(o);
        }
        steps
    }

    #[test]
    fn a_table_of_feeds_builds_the_channel_list() {
        let mut scan = Scan::new("plan", vec![tp(11_000_000), tp(11_100_000), tp(11_200_000)]);
        let mut n = 0;
        run(&mut scan, &mut |_| {
            n += 1;
            match n {
                1 => found(
                    10,
                    &[(100, false, "One", 0x01), (101, false, "Radio", 0x02)],
                    false,
                ),
                2 => Outcome::NoLock,
                _ => found(
                    11,
                    &[(200, true, "Pay", 0x19), (201, false, "Data", 0x0C + 0x20)],
                    false,
                ),
            }
        });
        let out = scan.finish();
        let names: Vec<&str> = out.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["One", "Radio", "Pay"]);
        assert_eq!(out[1].kind, Kind::Radio);
        assert!(out[2].scrambled && !out[2].playable());
        assert_eq!(
            out.iter().map(|s| s.number).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(*scan.phase(), Phase::Done);
        assert!(scan.progress().complete);
    }

    #[test]
    fn a_service_seen_on_two_transponders_is_listed_once() {
        let mut scan = Scan::new("plan", vec![tp(11_000_000), tp(11_100_000)]);
        run(&mut scan, &mut |_| {
            found(10, &[(100, false, "One", 0x01)], false)
        });
        assert_eq!(scan.finish().len(), 1);
    }

    #[test]
    fn the_nit_adds_transponders_once_and_never_loops() {
        let mut scan = Scan::new("plan", vec![tp(11_000_000)]);
        let steps = run(&mut scan, &mut |_| {
            found(10, &[(100, false, "One", 0x01)], true)
        });
        assert_eq!(steps, 1);
        let mut scan = Scan::new("plan", vec![tp(10_900_000)]);
        let mut calls = 0;
        let steps = run(&mut scan, &mut |t| {
            calls += 1;
            let _ = t;
            found(10 + calls, &[(100 + calls, false, "S", 0x01)], true)
        });
        assert_eq!(steps, 2);
    }

    #[test]
    fn lcn_numbers_win_and_others_fill_the_gaps() {
        let mut scan = Scan::new("plan", vec![tp(11_000_000)]);
        run(&mut scan, &mut |_| {
            found(
                10,
                &[(100, false, "Seven", 0x01), (101, false, "Other", 0x01)],
                true,
            )
        });
        let out = scan.finish();
        assert_eq!(out[0].number, 1);
        assert_eq!(out.iter().find(|s| s.name == "Seven").unwrap().number, 7);
    }

    #[test]
    fn cancel_keeps_progress_and_resume_continues_without_repeats() {
        let all: Vec<Tune> = (0..6).map(|i| tp(11_000_000 + i * 100_000)).collect();
        let mut scan = Scan::new("plan", all.clone());
        let mut n = 0u16;
        for _ in 0..2 {
            let t = scan.next_tune().unwrap();
            n += 1;
            let _ = t;
            scan.record(found(n, &[(100 + n, false, "S", 0x01)], false));
        }
        scan.next_tune().unwrap();
        let progress = scan.cancel();
        assert!(!progress.complete);
        assert_eq!(progress.queued.len(), 4);
        assert_eq!(progress.queued[0], all[2]);
        let kept = scan.finish();
        let mut resumed = Scan::resume("plan", &progress, kept).unwrap();
        let mut visited = Vec::new();
        run(&mut resumed, &mut |t| {
            visited.push(t.freq_khz);
            n += 1;
            found(n, &[(100 + n, false, "S", 0x01)], false)
        });
        assert_eq!(
            visited,
            all[2..].iter().map(|t| t.freq_khz).collect::<Vec<_>>()
        );
        assert_eq!(resumed.finish().len(), 6);
        assert!(Scan::resume("other", &progress, vec![]).is_none());
        assert!(Scan::resume("plan", &resumed.progress(), vec![]).is_none());
    }

    #[test]
    fn a_plan_with_the_same_frequency_twice_is_tuned_once() {
        let mut scan = Scan::new("plan", vec![tp(11_000_000), tp(11_000_000), tp(11_000_000)]);
        assert_eq!(run(&mut scan, &mut |_| Outcome::NoLock), 1);
    }

    #[test]
    fn random_feeds_always_end() {
        let mut seed = 7u32;
        for _ in 0..200 {
            let plan: Vec<Tune> = (0..8).map(|i| tp(11_000_000 + i * 50_000)).collect();
            let mut scan = Scan::new("p", plan);
            run(&mut scan, &mut |_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                match (seed >> 16) % 3 {
                    0 => Outcome::NoLock,
                    1 => found(
                        (seed >> 8) as u16 % 5,
                        &[((seed >> 4) as u16 % 4, false, "S", 1)],
                        true,
                    ),
                    _ => found(3, &[(9, false, "S", 1)], false),
                }
            });
            let keys: HashSet<String> = scan.finish().iter().map(|s| s.key.clone()).collect();
            assert_eq!(keys.len(), scan.finish().len());
        }
    }
}
