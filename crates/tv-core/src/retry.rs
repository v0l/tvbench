use std::time::Duration;

pub const BACKOFF_CAP: Duration = Duration::from_secs(300);

#[derive(Clone, Debug)]
pub struct Backoff {
    base: Duration,
    cap: Duration,
    wait: Duration,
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
            due: None,
        }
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
    fn nothing_is_due_until_a_failure_is_recorded() {
        let mut b = Backoff::new(s(15));
        assert!(!b.is_due(s(10_000)));
    }
}
