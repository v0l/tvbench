use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Wait,
    MarkGood,
    Reboot,
    Idle,
}

pub struct TrialGuard {
    is_trial: bool,
    started: Duration,
    timeout: Duration,
    frame_seen: bool,
    done: bool,
}

impl TrialGuard {
    pub fn new(is_trial: bool, now: Duration, timeout: Duration) -> TrialGuard {
        TrialGuard {
            is_trial,
            started: now,
            timeout,
            frame_seen: false,
            done: false,
        }
    }

    pub fn first_frame_seen(&mut self) {
        self.frame_seen = true;
    }

    pub fn poll(&mut self, now: Duration) -> Verdict {
        if !self.is_trial || self.done {
            return Verdict::Idle;
        }
        if now.saturating_sub(self.started) >= self.timeout {
            return Verdict::Reboot;
        }
        if self.frame_seen {
            self.done = true;
            return Verdict::MarkGood;
        }
        Verdict::Wait
    }
}
