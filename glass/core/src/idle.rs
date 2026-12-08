#[derive(Clone, Debug)]
pub struct IdleClock {
    timeout: f32,
    idle_for: f32,
}

impl IdleClock {
    pub fn new(timeout_secs: f32) -> Self {
        Self {
            timeout: timeout_secs,
            idle_for: 0.0,
        }
    }

    pub fn tick(&mut self, dt: f32) {
        self.idle_for += dt;
    }

    pub fn activity(&mut self) {
        self.idle_for = 0.0;
    }

    pub fn is_idle(&self) -> bool {
        self.timeout > 0.0 && self.idle_for >= self.timeout
    }

    pub fn idle_for(&self) -> f32 {
        self.idle_for
    }

    pub fn set_timeout(&mut self, secs: f32) {
        self.timeout = secs;
    }

    pub fn timeout(&self) -> f32 {
        self.timeout
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn becomes_idle_after_the_timeout_and_activity_resets_it() {
        let mut c = IdleClock::new(300.0);
        for _ in 0..299 {
            c.tick(1.0);
        }
        assert!(!c.is_idle());
        c.tick(1.0);
        assert!(c.is_idle());
        c.activity();
        assert!(!c.is_idle());
        assert_eq!(c.idle_for(), 0.0);
    }

    #[test]
    fn a_zero_timeout_means_never() {
        let mut c = IdleClock::new(0.0);
        c.tick(100000.0);
        assert!(!c.is_idle());
    }

    #[test]
    fn the_timeout_can_change_while_running() {
        let mut c = IdleClock::new(300.0);
        c.tick(100.0);
        c.set_timeout(60.0);
        assert!(c.is_idle());
    }
}
