use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tv_providers::tuner::scan::Clock;

#[derive(Clone, Default)]
pub struct VClock(Arc<AtomicU64>);

impl VClock {
    pub fn ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    pub fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
    pub fn advance(&self, by: Duration) {
        self.0.fetch_add(by.as_millis() as u64, Ordering::SeqCst);
    }
}

impl Clock for VClock {
    fn now(&self) -> Duration {
        Duration::from_millis(self.ms())
    }
}
