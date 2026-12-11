use std::sync::Arc;

use super::book::Kind;
use super::{Polarisation, Reading, System, Tune};

pub const SIGNAL_EVERY_MS: u64 = 1000;
pub const ETA_AFTER: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Current {
    pub freq_khz: u32,
    pub pol: Option<Polarisation>,
    pub symbol_rate: u32,
    pub system: System,
    pub modulation: String,
    pub started_ms: u64,
    pub reading: Option<Reading>,
    pub read_at_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    Locked,
    Searching,
    NoSignal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundService {
    pub key: String,
    pub name: String,
    pub number: u32,
    pub kind: Kind,
    pub encrypted: bool,
    pub hd: bool,
    pub freq_khz: u32,
    pub service_id: u16,
    pub pids: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub freq_khz: u32,
    pub pol: Option<Polarisation>,
    pub symbol_rate: u32,
    pub system: System,
    pub modulation: String,
    pub locked: bool,
    pub no_signal: bool,
    pub strength: u8,
    pub quality: u8,
    pub services_new: usize,
    pub took_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub elapsed_ms: u64,
    pub mean_ms: Option<u64>,
    pub eta_ms: Option<u64>,
    pub tv: usize,
    pub radio: usize,
    pub encrypted: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Starting,
    Waiting,
    Tuning,
    Between,
    Stopping,
    Finished,
    Stopped,
    Failed,
}

impl Phase {
    pub fn live(self) -> bool {
        matches!(
            self,
            Phase::Starting | Phase::Waiting | Phase::Tuning | Phase::Between | Phase::Stopping
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Board {
    pub phase: Phase,
    pub current: Option<Current>,
    pub next: Option<(u32, Option<Polarisation>)>,
    pub found: Arc<Vec<FoundService>>,
    pub rows: Arc<Vec<Row>>,
    pub started_ms: u64,
    pub lock_wait_ms: u64,
}

pub fn pol_letter(pol: Option<Polarisation>) -> &'static str {
    match pol {
        Some(Polarisation::Horizontal) => "H",
        Some(Polarisation::Vertical) => "V",
        Some(Polarisation::Left) => "L",
        Some(Polarisation::Right) => "R",
        None => "",
    }
}

pub fn tune_label(freq_khz: u32, pol: Option<Polarisation>) -> String {
    let p = pol_letter(pol);
    if p.is_empty() {
        format!("{} MHz", freq_khz / 1000)
    } else {
        format!("{} MHz {p}", freq_khz / 1000)
    }
}

pub fn system_label(system: System, modulation: &str) -> String {
    if modulation.is_empty() {
        system.label().to_string()
    } else {
        format!("{} {}", system.label(), modulation.to_uppercase())
    }
}

impl Board {
    pub fn new(now_ms: u64, lock_wait_ms: u64) -> Board {
        Board {
            started_ms: now_ms,
            lock_wait_ms,
            ..Board::default()
        }
    }

    pub fn found_mut(&mut self) -> &mut Vec<FoundService> {
        Arc::make_mut(&mut self.found)
    }

    pub fn rows_mut(&mut self) -> &mut Vec<Row> {
        Arc::make_mut(&mut self.rows)
    }

    pub fn begin(&mut self, tune: &Tune, now_ms: u64) {
        self.phase = Phase::Tuning;
        self.next = None;
        self.current = Some(Current {
            freq_khz: tune.freq_khz,
            pol: tune.pol,
            symbol_rate: tune.symbol_rate,
            system: tune.system,
            modulation: tune.modulation.clone(),
            started_ms: now_ms,
            reading: None,
            read_at_ms: 0,
        });
    }

    pub fn signal(&mut self, reading: Option<Reading>, now_ms: u64) -> bool {
        let Some(cur) = self.current.as_mut() else {
            return false;
        };
        let Some(r) = reading else { return false };
        let due = cur.reading.is_none()
            || now_ms.saturating_sub(cur.read_at_ms) >= SIGNAL_EVERY_MS
            || (r.locked && cur.reading.is_some_and(|c| !c.locked));
        if !due || cur.reading == Some(r) {
            return false;
        }
        cur.reading = Some(r);
        cur.read_at_ms = now_ms;
        true
    }

    pub fn services(&mut self, list: Vec<FoundService>) -> bool {
        let mut changed = false;
        for s in list {
            let known = self.found.iter().position(|f| f.key == s.key);
            match known {
                Some(i) => {
                    let old = &self.found[i];
                    if old.encrypted != s.encrypted || old.pids != s.pids || old.hd != s.hd {
                        let old = &mut Arc::make_mut(&mut self.found)[i];
                        old.encrypted = s.encrypted;
                        old.pids = s.pids;
                        old.hd = s.hd;
                        changed = true;
                    }
                }
                None => {
                    let mut s = s;
                    s.number = self.found.len() as u32 + 1;
                    Arc::make_mut(&mut self.found).push(s);
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn finish(&mut self, no_lock: bool, services_new: usize, reading: Option<Reading>, now_ms: u64) {
        let Some(cur) = self.current.as_ref() else {
            return;
        };
        let r = reading.or(cur.reading).unwrap_or_default();
        let row = Row {
            freq_khz: cur.freq_khz,
            pol: cur.pol,
            symbol_rate: cur.symbol_rate,
            system: cur.system,
            modulation: cur.modulation.clone(),
            locked: r.locked && !no_lock,
            no_signal: no_lock,
            strength: r.strength,
            quality: r.quality,
            services_new,
            took_ms: now_ms.saturating_sub(cur.started_ms),
        };
        Arc::make_mut(&mut self.rows).push(row);
        self.phase = Phase::Between;
    }

    pub fn lock(&self, now_ms: u64) -> Lock {
        let Some(cur) = &self.current else {
            return Lock::NoSignal;
        };
        if cur.reading.is_some_and(|r| r.locked) {
            Lock::Locked
        } else if now_ms.saturating_sub(cur.started_ms) >= self.lock_wait_ms {
            Lock::NoSignal
        } else {
            Lock::Searching
        }
    }

    pub fn totals(&self, now_ms: u64, total: usize, done: usize) -> Totals {
        let count = |k: Kind| self.found.iter().filter(|f| f.kind == k).count();
        let mean_ms = (!self.rows.is_empty())
            .then(|| self.rows.iter().map(|r| r.took_ms).sum::<u64>() / self.rows.len() as u64);
        let eta_ms = mean_ms
            .filter(|_| self.rows.len() >= ETA_AFTER)
            .map(|m| m * total.saturating_sub(done) as u64);
        Totals {
            elapsed_ms: now_ms.saturating_sub(self.started_ms),
            mean_ms,
            eta_ms,
            tv: count(Kind::Tv),
            radio: count(Kind::Radio),
            encrypted: self.found.iter().filter(|f| f.encrypted).count(),
        }
    }
}

pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tune(khz: u32) -> Tune {
        Tune::satellite(khz, Polarisation::Vertical, 23_000, true)
    }

    fn svc(key: &str, kind: Kind, enc: bool) -> FoundService {
        FoundService {
            key: key.into(),
            name: key.into(),
            number: 0,
            kind,
            encrypted: enc,
            hd: false,
            freq_khz: 10_847_000,
            service_id: 1,
            pids: vec![0],
        }
    }

    fn rd(locked: bool, strength: u8) -> Option<Reading> {
        Some(Reading {
            locked,
            strength,
            quality: 50,
        })
    }

    #[test]
    fn the_current_transponder_follows_the_live_signal_at_most_once_a_second() {
        let mut b = Board::new(0, 4000);
        b.begin(&tune(10_847_000), 100);
        assert_eq!(b.lock(100), Lock::Searching);
        assert!(b.signal(rd(false, 20), 200));
        assert!(!b.signal(rd(false, 30), 700), "too soon");
        assert!(b.signal(rd(false, 30), 1300));
        assert_eq!(b.current.as_ref().unwrap().reading.unwrap().strength, 30);
        assert!(b.signal(rd(true, 80), 1400), "a lock shows at once");
        assert_eq!(b.lock(1400), Lock::Locked);
        assert!(!b.signal(None, 5000));
    }

    #[test]
    fn a_transponder_that_never_locks_turns_to_no_signal_after_the_lock_wait() {
        let mut b = Board::new(0, 4000);
        b.begin(&tune(10_847_000), 0);
        b.signal(rd(false, 9), 0);
        assert_eq!(b.lock(3999), Lock::Searching);
        assert_eq!(b.lock(4000), Lock::NoSignal);
    }

    #[test]
    fn services_are_listed_once_numbered_in_order_and_refined_later() {
        let mut b = Board::new(0, 4000);
        assert!(b.services(vec![svc("a", Kind::Tv, false), svc("b", Kind::Radio, false)]));
        assert!(!b.services(vec![svc("a", Kind::Tv, false)]));
        assert!(b.services(vec![svc("a", Kind::Tv, true)]));
        assert_eq!(b.found.len(), 2);
        assert_eq!(b.found.iter().map(|f| f.number).collect::<Vec<_>>(), vec![1, 2]);
        let t = b.totals(0, 10, 0);
        assert_eq!((t.tv, t.radio, t.encrypted), (1, 1, 1));
    }

    #[test]
    fn rows_record_how_long_each_took_and_the_eta_is_measured_after_three() {
        let mut b = Board::new(0, 4000);
        let mut now = 0;
        for (i, took) in [10_000u64, 14_000, 12_000, 12_000].into_iter().enumerate() {
            b.begin(&tune(10_714_000 + i as u32 * 100_000), now);
            b.signal(rd(true, 70), now + 100);
            now += took;
            b.finish(false, 2, None, now);
            let t = b.totals(now, 10, i + 1);
            match i {
                0 | 1 => assert_eq!(t.eta_ms, None, "needs {ETA_AFTER} transponders"),
                2 => assert_eq!(t.eta_ms, Some(12_000 * 7)),
                _ => assert_eq!(t.eta_ms, Some(12_000 * 6)),
            }
        }
        assert_eq!(b.rows[1].took_ms, 14_000);
        assert_eq!(b.rows[0].strength, 70);
        assert!(b.rows[0].locked && !b.rows[0].no_signal);
        assert_eq!(b.totals(48_000, 10, 4).elapsed_ms, 48_000);
        assert_eq!(clock(252_000), "04:12");
    }

    #[test]
    fn a_no_lock_finish_is_a_no_signal_row() {
        let mut b = Board::new(0, 4000);
        b.begin(&tune(10_847_000), 0);
        b.signal(rd(false, 9), 10);
        b.finish(true, 0, None, 4000);
        let r = &b.rows[0];
        assert!(r.no_signal && !r.locked);
        assert_eq!(r.strength, 9);
        assert_eq!(b.phase, Phase::Between);
        assert_eq!(
            b.current.as_ref().unwrap().freq_khz,
            10_847_000,
            "kept until the next begin"
        );
        b.begin(&tune(10_862_000), 4100);
        assert_eq!(b.phase, Phase::Tuning);
        assert_eq!(b.current.as_ref().unwrap().freq_khz, 10_862_000);
    }

    #[test]
    fn labels_name_pol_rate_and_system() {
        assert_eq!(tune_label(10_847_000, Some(Polarisation::Vertical)), "10847 MHz V");
        assert_eq!(system_label(System::DvbS2, "8psk"), "DVB-S2 8PSK");
    }
}
