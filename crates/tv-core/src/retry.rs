use std::time::Duration;

pub const BACKOFF_CAP: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Wait(Duration),
    Empty,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Backoff {
    base: Duration,
    cap: Duration,
    wait: Duration,
    idle: Duration,
    due: Option<Duration>,
}

impl Backoff {
    pub fn new(base: Duration) -> Backoff {
        Backoff::with_cap(base, BACKOFF_CAP)
    }

    pub fn with_cap(base: Duration, cap: Duration) -> Backoff {
        Backoff {
            base,
            cap,
            wait: base,
            idle: base,
            due: None,
        }
    }

    pub fn with_idle(mut self, idle: Duration) -> Backoff {
        self.idle = idle;
        self
    }

    pub fn rearm(&mut self, outcome: Outcome, now: Duration, frame: Duration) -> Duration {
        let delay = match outcome {
            Outcome::Wait(d) => {
                self.wait = self.base;
                d
            }
            Outcome::Empty => {
                self.wait = self.base;
                self.idle
            }
            Outcome::Failed => {
                let d = self.wait;
                self.wait = (self.wait * 2).min(self.cap);
                d
            }
        }
        .max(frame);
        self.due = Some(now + delay);
        delay
    }

    pub fn is_ready(&self, now: Duration) -> bool {
        self.due.is_none_or(|d| now >= d)
    }

    pub fn remaining(&self, now: Duration) -> Duration {
        self.due.map_or(Duration::ZERO, |d| d.saturating_sub(now))
    }

    pub fn failed(&mut self, now: Duration) {
        self.due = Some(now + self.wait);
        self.wait = (self.wait * 2).min(self.cap);
    }

    pub fn reset(&mut self) {
        self.wait = self.base;
        self.due = None;
    }

    pub fn cancel(&mut self) {
        self.due = None;
    }

    pub fn is_due(&mut self, now: Duration) -> bool {
        match self.due {
            Some(d) if now >= d => {
                self.due = None;
                true
            }
            _ => false,
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.due.is_some()
    }

    pub fn set_base(&mut self, base: Duration) {
        self.base = base;
        self.wait = base;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn waits_double_from_the_timeout_up_to_the_cap() {
        let mut b = Backoff::new(s(15));
        let mut now = s(0);
        let mut waits = Vec::new();
        for _ in 0..7 {
            b.failed(now);
            let mut t = now;
            while !b.is_due(t) {
                t += s(1);
            }
            waits.push((t - now).as_secs());
            now = t;
        }
        assert_eq!(waits, vec![15, 30, 60, 120, 240, 300, 300]);
    }

    #[test]
    fn reset_starts_again_from_the_timeout() {
        let mut b = Backoff::new(s(15));
        b.failed(s(0));
        b.failed(s(15));
        b.reset();
        assert!(!b.is_waiting());
        b.failed(s(100));
        assert!(!b.is_due(s(114)));
        assert!(b.is_due(s(115)));
    }

    #[test]
    fn rearm_waits_the_idle_delay_for_nothing_to_do_and_never_less_than_a_frame() {
        let frame = Duration::from_millis(17);
        let mut b = Backoff::new(s(15)).with_idle(s(60));
        assert!(b.is_ready(s(0)));
        assert_eq!(b.rearm(Outcome::Empty, s(0), frame), s(60));
        assert!(!b.is_ready(s(59)));
        assert!(b.is_ready(s(60)));
        assert_eq!(b.rearm(Outcome::Wait(Duration::ZERO), s(60), frame), frame);
        assert_eq!(b.remaining(s(60)), frame);
    }

    #[test]
    fn rearm_backs_off_failures_and_a_wait_resets_them() {
        let mut b = Backoff::new(s(15));
        let f = Duration::from_millis(17);
        let waits: Vec<u64> = (0..7)
            .map(|_| b.rearm(Outcome::Failed, s(0), f).as_secs())
            .collect();
        assert_eq!(waits, vec![15, 30, 60, 120, 240, 300, 300]);
        b.rearm(Outcome::Wait(s(1)), s(0), f);
        assert_eq!(b.rearm(Outcome::Failed, s(0), f), s(15));
    }

    #[test]
    fn nothing_is_due_until_a_failure_is_recorded() {
        let mut b = Backoff::new(s(15));
        assert!(!b.is_due(s(10_000)));
    }
}
