use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use super::book::{Kind, Progress, Service};
use super::progress::FoundService;
use super::mpegts::{
    self, Delivery, Nit, Pat, Pmt, Polarisation, Sdt, SectionReader, parse_nit, parse_pat,
    parse_bat, parse_pmt, parse_sdt, service_kind, Bat,
};
use super::{System, TsStream, Tune, TunerBackend, TunerError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub pat: Pat,
    pub sdt: Option<Sdt>,
    pub nit: Option<Nit>,
    pub bats: Vec<Bat>,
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
    bouquets: HashMap<String, Vec<String>>,
    done: Vec<(u32, String)>,
    total: usize,
    phase: Phase,
    listed: HashSet<(u16, u16)>,
    tried: HashSet<(u32, Option<Polarisation>)>,
    resumed: HashSet<u32>,
    cut: usize,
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
            bouquets: HashMap::new(),
            done: Vec::new(),
            total: 0,
            phase: Phase::Idle,
            listed: HashSet::new(),
            tried: HashSet::new(),
            resumed: HashSet::new(),
            cut: 0,
        };
        for t in transponders {
            s.enqueue(t);
        }
        s.total = s.queue.len();
        s
    }

    pub fn ordered(plan: &str, transponders: Vec<Tune>, known_empty: &HashSet<u32>) -> Scan {
        let (empty, rest): (Vec<Tune>, Vec<Tune>) = transponders
            .into_iter()
            .partition(|t| known_empty.contains(&t.freq_khz));
        Scan::new(plan, rest.into_iter().chain(empty).collect())
    }

    pub fn listed(&self) -> &HashSet<(u16, u16)> {
        &self.listed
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
            s.resumed.insert(d.0);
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

    fn announce(&mut self, t: Tune, announced: &mut Vec<Tune>) {
        let key = tune_key(&t);
        if self.tried.contains(&key)
            || self.resumed.contains(&t.freq_khz)
            || announced.iter().any(|a| tune_key(a) == key)
        {
            return;
        }
        self.queue.retain(|q| tune_key(q) != key);
        self.visited.insert(key);
        announced.push(t);
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn peek_next(&self) -> Option<&Tune> {
        if self.phase == Phase::Cancelled {
            return None;
        }
        self.queue.front()
    }

    pub fn next_tune(&mut self) -> Option<Tune> {
        if self.phase == Phase::Cancelled {
            return None;
        }
        match self.queue.pop_front() {
            Some(t) => {
                self.tried.insert(tune_key(&t));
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
                    Some(r) => format!(
                        "{}, quality {}%",
                        tv_core::count::counted(n, "new service"),
                        r.quality
                    ),
                    None => tv_core::count::counted(n, "new service"),
                }
            }
        };
        self.done.push((t.freq_khz, label));
        added
    }

    fn absorb(&mut self, tune: &Tune, f: Found) -> usize {
        let mut added = 0;
        for bat in &f.bats {
            for tr in &bat.transports {
                let key_of = |sid: u16| service_key(tr.original_network_id, tr.ts_id, sid);
                if !bat.name.is_empty() {
                    for (sid, _) in &tr.services {
                        let names = self.bouquets.entry(key_of(*sid)).or_default();
                        if !names.contains(&bat.name) {
                            names.push(bat.name.clone());
                        }
                    }
                }
                for (sid, n) in &tr.lcn {
                    self.lcn.entry(key_of(*sid)).or_insert(*n);
                }
                for (sid, _, n) in &tr.numbers {
                    self.lcn.entry(key_of(*sid)).or_insert(*n);
                }
            }
        }
        if let Some(nit) = &f.nit {
            let mut announced: Vec<Tune> = Vec::new();
            for tr in &nit.transports {
                self.listed.insert((tr.original_network_id, tr.ts_id));
                for (sid, lcn) in &tr.lcn {
                    self.lcn.insert(
                        service_key(nit_onid(tr.original_network_id), tr.ts_id, *sid),
                        *lcn,
                    );
                }
                if let Some(next) = tune_from_delivery(tune, tr.delivery) {
                    self.announce(next, &mut announced);
                }
            }
            for t in announced.into_iter().rev() {
                self.queue.push_front(t);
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
                provider: svc.provider.clone(),
                bouquets: Vec::new(),
                lcn: None,
                hd: mpegts::is_hd(svc.service_type),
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

    pub fn truncated(mut self, cut: usize) -> Scan {
        self.cut = cut;
        self
    }

    pub fn never_tuned(&self) -> usize {
        self.queue.len() + self.cut
    }

    pub fn tuned(&self) -> usize {
        self.done.len()
    }

    pub fn planned(&self) -> usize {
        self.done.len() + self.never_tuned()
    }

    pub fn progress(&self) -> Progress {
        Progress {
            plan: self.plan.clone(),
            done: self.done.clone(),
            queued: self.queue.iter().cloned().collect(),
            complete: self.phase == Phase::Done && self.cut == 0,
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
        for s in out.iter_mut() {
            if let Some(n) = self.lcn.get(&s.key) {
                s.lcn = Some(*n as u32);
            }
            if let Some(b) = self.bouquets.get(&s.key) {
                s.bouquets = b.clone();
            }
        }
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
        out.sort_by_key(|s| (s.lcn.is_none(), s.number, s.name.clone()));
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
            lock_wait: Duration::from_millis(2500),
            table_wait: Duration::from_millis(7500),
        }
    }
}

pub trait Clock {
    fn now(&self) -> Duration;
}

pub struct WallClock(Instant);

impl WallClock {
    pub fn new() -> WallClock {
        WallClock(Instant::now())
    }
}

impl Default for WallClock {
    fn default() -> WallClock {
        WallClock::new()
    }
}

impl Clock for WallClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

const POLL: Duration = Duration::from_millis(250);

struct Multi<T> {
    parts: std::collections::BTreeMap<u8, T>,
    last: u8,
}

impl<T> Multi<T> {
    fn new() -> Multi<T> {
        Multi {
            parts: std::collections::BTreeMap::new(),
            last: 0,
        }
    }

    fn add(&mut self, section: &[u8], parsed: Option<T>) {
        if let (Some(p), Some(&n), Some(&last)) = (parsed, section.get(6), section.get(7)) {
            self.last = last;
            self.parts.entry(n).or_insert(p);
        }
    }

    fn complete(&self) -> bool {
        !self.parts.is_empty() && (0..=self.last).all(|n| self.parts.contains_key(&n))
    }

    fn started(&self) -> bool {
        !self.parts.is_empty()
    }
}

struct Gathered {
    pat: Multi<Pat>,
    sdt: Multi<Sdt>,
    nit: Multi<Nit>,
    bats: Vec<Bat>,
    pmts: HashMap<u16, Pmt>,
}

impl Gathered {
    fn has_tables(&self, known: &HashSet<(u16, u16)>) -> bool {
        if !self.pat.complete() || !self.sdt.complete() {
            return false;
        }
        let ids = self.pat.parts.values().next().zip(self.sdt.parts.values().next());
        self.nit.complete()
            || ids.is_some_and(|(p, s)| known.contains(&(s.original_network_id, p.ts_id)))
    }

    fn merged_pat(&self) -> Option<Pat> {
        let mut it = self.pat.parts.values();
        let mut out = it.next()?.clone();
        for p in it {
            out.programs.extend(p.programs.iter().copied());
        }
        Some(out)
    }

    fn merged_sdt(&self) -> Option<Sdt> {
        let mut it = self.sdt.parts.values();
        let mut out = it.next()?.clone();
        for p in it {
            out.services.extend(p.services.iter().cloned());
        }
        Some(out)
    }

    fn merged_nit(&self) -> Option<Nit> {
        let mut it = self.nit.parts.values();
        let mut out = it.next()?.clone();
        for p in it {
            out.transports.extend(p.transports.iter().cloned());
        }
        Some(out)
    }
}

pub trait Watch {
    fn signal(&mut self, reading: Option<super::Reading>);
    fn services(&mut self, list: Vec<FoundService>);
}

pub struct Quiet;

impl Watch for Quiet {
    fn signal(&mut self, _: Option<super::Reading>) {}
    fn services(&mut self, _: Vec<FoundService>) {}
}

fn feed(
    stream: &mut dyn TsStream,
    reader: &mut SectionReader,
    wait: Duration,
    g: &mut Gathered,
) -> Result<(), TunerError> {
    let chunk = match stream.read(wait) {
        Ok(c) => c,
        Err(TunerError::Timeout) => return Ok(()),
        Err(e) => return Err(e),
    };
    for packet in chunk.chunks(mpegts::PACKET) {
        for (_, s) in reader.push(packet) {
            match mpegts::table_id(&s) {
                Some(mpegts::TABLE_PAT) => g.pat.add(&s, parse_pat(&s)),
                Some(mpegts::TABLE_SDT_ACTUAL) => g.sdt.add(&s, parse_sdt(&s)),
                Some(mpegts::TABLE_NIT_ACTUAL) => g.nit.add(&s, parse_nit(&s)),
                Some(mpegts::TABLE_BAT) => {
                    if let Some(b) = parse_bat(&s) {
                        g.bats.push(b);
                    }
                }
                _ => {
                    if let Some(p) = parse_pmt(&s) {
                        g.pmts.insert(p.program, p);
                    }
                }
            }
        }
    }
    Ok(())
}

fn pmt_pids_of(pat: &Pat) -> Vec<u16> {
    let mut pids: Vec<u16> = pat.programs.iter().map(|(_, pid)| *pid).collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

fn is_hd(service_type: u8) -> bool {
    mpegts::is_hd(service_type)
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
    collect_with(
        backend,
        tune,
        timing,
        &WallClock::new(),
        &HashSet::new(),
        &mut Quiet,
    )
}

pub fn collect_with(
    backend: &dyn TunerBackend,
    tune: &Tune,
    timing: &Collect,
    clock: &dyn Clock,
    known_nit: &HashSet<(u16, u16)>,
    watch: &mut dyn Watch,
) -> Result<Outcome, TunerError> {
    let mut stream = match backend.open(tune, &[0, 16, 17]) {
        Ok(s) => s,
        Err(TunerError::NoLock) => return Ok(Outcome::NoLock),
        Err(e) => return Err(e),
    };
    watch.signal(stream.signal());
    let started = clock.now();
    let table_deadline = started + timing.lock_wait + timing.table_wait;
    let mut reader = SectionReader::new();
    let mut g = Gathered {
        pat: Multi::new(),
        sdt: Multi::new(),
        nit: Multi::new(),
        bats: Vec::new(),
        pmts: HashMap::new(),
    };
    let mut listed = false;
    loop {
        let now = clock.now();
        if g.has_tables(known_nit) || now >= table_deadline {
            break;
        }
        let reading = stream.signal();
        watch.signal(reading);
        if !listed && let (Some(p), Some(s)) = (g.merged_pat(), g.merged_sdt()) {
            listed = true;
            watch.services(live_services(tune, &p, &s, &HashMap::new()));
        }
        if now >= started + timing.lock_wait
            && !g.pat.started()
            && !g.sdt.started()
            && reading.is_some_and(|r| !r.locked)
        {
            return Ok(Outcome::NoLock);
        }
        feed(stream.as_mut(), &mut reader, POLL.min(table_deadline - now), &mut g)?;
    }
    let Some(pat) = g.merged_pat() else {
        return Ok(Outcome::NoLock);
    };
    let wanted = pmt_pids_of(&pat);
    if !wanted.is_empty() {
        let mut pmt_stream: Option<Box<dyn TsStream>> = None;
        let mut pmt_reader = SectionReader::new();
        if !stream.add_pids(&wanted) {
            let mut pids = vec![0u16];
            pids.extend(&wanted);
            match backend.open(tune, &pids) {
                Ok(s) => pmt_stream = Some(s),
                Err(TunerError::Busy) | Err(TunerError::NoLock) => {}
                Err(e) => return Err(e),
            }
        }
        let pmt_deadline = clock.now() + timing.table_wait / 4;
        while g.pmts.len() < pat.programs.len() {
            let now = clock.now();
            if now >= pmt_deadline {
                break;
            }
            watch.signal(stream.signal());
            let wait = POLL.min(pmt_deadline - now);
            match pmt_stream.as_mut() {
                Some(s) => feed(s.as_mut(), &mut pmt_reader, wait, &mut g)?,
                None => feed(stream.as_mut(), &mut reader, wait, &mut g)?,
            }
        }
    }
    let reading = stream.signal();
    watch.signal(reading);
    if let Some(s) = g.merged_sdt() {
        watch.services(live_services(tune, &pat, &s, &g.pmts));
    }
    Ok(Outcome::Found(Box::new(Found {
        pat,
        sdt: g.merged_sdt(),
        nit: g.merged_nit(),
        bats: g.bats,
        pmts: g.pmts,
        reading,
    })))
}

#[cfg(test)]
mod tests {
    use super::super::mpegts::build::*;
    use super::super::mpegts::EsKind;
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
            bats: Vec::new(),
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
        assert_eq!(out[0].name, "Seven");
        assert_eq!(out[1].number, 1);
        assert_eq!(out.iter().find(|s| s.name == "Seven").unwrap().number, 7);
    }

    #[test]
    fn bouquets_lcn_provider_and_hd_reach_the_stored_services() {
        let mut scan = Scan::new("plan", vec![tp(11_000_000)]);
        run(&mut scan, &mut |_| {
            let Outcome::Found(mut f) = found(
                10,
                &[(100, false, "BBC One HD", 0x19), (101, false, "ITV", 0x01)],
                false,
            ) else {
                unreachable!()
            };
            let mut d = service_list_descriptor(&[(100, 0x19)]);
            d.extend(sky_numbers_descriptor(1, &[(100, 0x19, 101)]));
            f.bats = vec![parse_bat(&bat(0x1004, "Sky Bouquet 4", &[(10, 2, d)])).unwrap()];
            Outcome::Found(f)
        });
        let out = scan.finish();
        let one = out.iter().find(|s| s.name == "BBC One HD").unwrap();
        assert_eq!(one.number, 101);
        assert_eq!(one.lcn, Some(101));
        assert_eq!(one.bouquets, vec!["Sky Bouquet 4".to_string()]);
        assert_eq!(one.provider, "P");
        assert!(one.hd);
        let itv = out.iter().find(|s| s.name == "ITV").unwrap();
        assert_eq!(itv.lcn, None);
        assert!(!itv.hd);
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

    const RTE_RADIO_1_PMT: &[u8] =
        include_bytes!("../../tests/fixtures/satip/rte_radio_1_pmt.bin");

    #[test]
    fn an_audio_only_service_asks_for_pat_pmt_and_audio_pids_and_no_video() {
        let pmt = parse_pmt(RTE_RADIO_1_PMT).expect("the recorded PMT parses");
        assert!(pmt.streams.iter().all(|s| s.kind != EsKind::Video));
        assert!(pmt.streams.iter().any(|s| s.kind == EsKind::Audio && s.pid == 2325));
        let sid = pmt.program;
        let pat = parse_pat(&pat(2023, 16, &[(sid, 292)])).unwrap();
        let sdt = parse_sdt(&sdt(
            2023,
            2,
            &[(sid, false, service_descriptor(0x02, "RTE", "RTE Radio 1"))],
        ))
        .unwrap();
        let tune = Tune::satellite(12_148_500, Polarisation::Horizontal, 27_500, true);
        let found = live_services(&tune, &pat, &sdt, &HashMap::from([(sid, pmt)]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::Radio);
        assert_eq!(
            found[0].pids,
            vec![0, 17, 18, 292, 2325, 3840, 3841, 3842, 3843, 3844]
        );
        let url = super::super::satip::query(&tune, &found[0].pids);
        assert!(url.ends_with("pids=0,17,18,292,2325,3840,3841,3842,3843,3844"), "{url}");
    }
}
