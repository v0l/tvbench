pub const FRAME_PERIOD_SECS: f32 = 1.0 / 60.0;
pub const IDLE_SECS: f32 = 60.0;
pub const FAILURE_BASE_SECS: f32 = 15.0;
pub const FAILURE_CAP_SECS: f32 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Progress,
    Empty,
    Failed,
    Never,
}

#[derive(Clone, Debug)]
pub struct Rearm {
    idle: f32,
    base: f32,
    cap: f32,
    failures: u32,
}

impl Default for Rearm {
    fn default() -> Self {
        Rearm::new(IDLE_SECS, FAILURE_BASE_SECS, FAILURE_CAP_SECS)
    }
}

impl Rearm {
    pub fn new(idle: f32, base: f32, cap: f32) -> Rearm {
        Rearm {
            idle: idle.max(FRAME_PERIOD_SECS),
            base: base.max(FRAME_PERIOD_SECS),
            cap: cap.max(base).max(FRAME_PERIOD_SECS),
            failures: 0,
        }
    }

    pub fn delay(&mut self, outcome: Outcome, after_progress: f32, never: f32) -> f32 {
        let secs = match outcome {
            Outcome::Progress => {
                self.failures = 0;
                after_progress
            }
            Outcome::Empty => {
                self.failures = 0;
                self.idle
            }
            Outcome::Failed => {
                let wait = self.base * 2f32.powi(self.failures.min(16) as i32);
                self.failures = self.failures.saturating_add(1);
                wait.min(self.cap)
            }
            Outcome::Never => never,
        };
        secs.max(FRAME_PERIOD_SECS)
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_to_do_waits_the_idle_delay_and_never_less_than_a_frame() {
        let mut r = Rearm::default();
        assert_eq!(r.delay(Outcome::Empty, 0.0, 3600.0), IDLE_SECS);
        assert_eq!(r.delay(Outcome::Progress, 0.0, 3600.0), FRAME_PERIOD_SECS);
        assert_eq!(r.delay(Outcome::Never, 0.0, 3600.0), 3600.0);
    }

    #[test]
    fn failures_back_off_to_the_cap_and_progress_resets() {
        let mut r = Rearm::default();
        let waits: Vec<f32> = (0..7).map(|_| r.delay(Outcome::Failed, 0.0, 0.0)).collect();
        assert_eq!(waits, vec![15.0, 30.0, 60.0, 120.0, 240.0, 300.0, 300.0]);
        r.delay(Outcome::Progress, 0.0, 0.0);
        assert_eq!(r.failures(), 0);
        assert_eq!(r.delay(Outcome::Failed, 0.0, 0.0), 15.0);
    }
}
