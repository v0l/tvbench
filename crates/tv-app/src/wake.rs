use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const IDLE_WAKE: Duration = Duration::from_millis(250);
pub const EXTERNAL_ACTIVE: Duration = Duration::from_secs(1);
pub const INPUT_ACTIVE_SECS: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sources {
    pub recent_input: bool,
    pub external_event: bool,
    pub pending_job: bool,
    pub image_in_flight: bool,
    pub player_active: bool,
    pub toast: bool,
    pub screensaver: bool,
    pub overlay_flow: bool,
}

impl Sources {
    pub fn any(&self) -> bool {
        self.recent_input
            || self.external_event
            || self.pending_job
            || self.image_in_flight
            || self.player_active
            || self.toast
            || self.screensaver
            || self.overlay_flow
    }
}

#[derive(Debug, PartialEq)]
pub enum Wake {
    Sleep(Instant),
    Redraw,
}

pub fn next_wake(sources: &Sources, last_redraw: Instant, now: Instant, frame: Duration) -> Wake {
    let step = if sources.any() { frame } else { IDLE_WAKE };
    let deadline = last_redraw + step;
    if now >= deadline {
        Wake::Redraw
    } else {
        Wake::Sleep(deadline)
    }
}

type Hook = Arc<dyn Fn() + Send + Sync>;

static HOOK: Mutex<Option<Hook>> = Mutex::new(None);
static FLAG: AtomicBool = AtomicBool::new(false);

pub fn install(hook: impl Fn() + Send + Sync + 'static) {
    *HOOK.lock().unwrap() = Some(Arc::new(hook));
}

pub fn notify() {
    NOTIFIES.fetch_add(1, Ordering::SeqCst);
    FLAG.store(true, Ordering::SeqCst);
    let hook = HOOK.lock().unwrap().clone();
    if let Some(hook) = hook {
        hook();
    }
}

pub fn take() -> bool {
    FLAG.swap(false, Ordering::SeqCst)
}

static NOTIFIES: AtomicU64 = AtomicU64::new(0);

pub fn notify_count() -> u64 {
    NOTIFIES.load(Ordering::SeqCst)
}

pub fn until_next_minute(secs_since_epoch: f64) -> Duration {
    let into = secs_since_epoch.rem_euclid(60.0);
    Duration::from_secs_f64((60.0 - into).max(0.001))
}

pub fn spawn_clock_ticker() {
    std::thread::spawn(|| {
        loop {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            std::thread::sleep(until_next_minute(now) + Duration::from_millis(20));
            notify();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_micros(16_667);

    fn each_source() -> Vec<(&'static str, Sources)> {
        vec![
            (
                "recent input",
                Sources {
                    recent_input: true,
                    ..Default::default()
                },
            ),
            (
                "external event",
                Sources {
                    external_event: true,
                    ..Default::default()
                },
            ),
            (
                "pending job or open",
                Sources {
                    pending_job: true,
                    ..Default::default()
                },
            ),
            (
                "image in flight",
                Sources {
                    image_in_flight: true,
                    ..Default::default()
                },
            ),
            (
                "player active",
                Sources {
                    player_active: true,
                    ..Default::default()
                },
            ),
            (
                "toast",
                Sources {
                    toast: true,
                    ..Default::default()
                },
            ),
            (
                "screensaver",
                Sources {
                    screensaver: true,
                    ..Default::default()
                },
            ),
            (
                "setup or source flow",
                Sources {
                    overlay_flow: true,
                    ..Default::default()
                },
            ),
        ]
    }

    #[test]
    fn the_clock_ticker_fires_at_the_minute_boundary() {
        assert_eq!(until_next_minute(120.0), Duration::from_secs(60));
        assert_eq!(until_next_minute(119.5), Duration::from_millis(500));
        assert!(until_next_minute(59.9999) <= Duration::from_millis(1));
    }

    #[test]
    fn an_idle_loop_woken_by_notify_redraws_within_one_frame_of_it() {
        let t0 = Instant::now();
        let idle = Sources::default();
        let late = t0 + Duration::from_millis(100);
        let external = Sources {
            external_event: true,
            ..Default::default()
        };
        assert_eq!(
            next_wake(&idle, t0, late, FRAME),
            Wake::Sleep(t0 + IDLE_WAKE)
        );
        assert_eq!(next_wake(&external, t0, late, FRAME), Wake::Redraw);
    }

    #[test]
    fn every_source_wakes_within_one_frame_and_none_waits_the_idle_deadline() {
        let t0 = Instant::now();
        for (name, s) in each_source() {
            assert!(s.any(), "{name}");
            assert_eq!(
                next_wake(&s, t0, t0, FRAME),
                Wake::Sleep(t0 + FRAME),
                "{name}"
            );
            assert_eq!(next_wake(&s, t0, t0 + FRAME, FRAME), Wake::Redraw, "{name}");
        }
        let idle = Sources::default();
        assert!(!idle.any());
        assert_eq!(next_wake(&idle, t0, t0, FRAME), Wake::Sleep(t0 + IDLE_WAKE));
        assert_eq!(next_wake(&idle, t0, t0 + IDLE_WAKE, FRAME), Wake::Redraw);
    }

    #[test]
    fn an_idle_loop_wakes_at_most_four_times_a_second() {
        let t0 = Instant::now();
        let (mut now, mut last, mut wakes) = (t0, t0, 0);
        while now < t0 + Duration::from_secs(10) {
            match next_wake(&Sources::default(), last, now, FRAME) {
                Wake::Sleep(until) => now = until,
                Wake::Redraw => {
                    last = now;
                    wakes += 1;
                    now += Duration::from_micros(1);
                }
            }
        }
        assert!(wakes <= 41, "{wakes}");
    }

    #[test]
    fn an_active_loop_wakes_at_the_refresh_rate() {
        let t0 = Instant::now();
        let s = Sources {
            player_active: true,
            ..Default::default()
        };
        let (mut now, mut last, mut wakes) = (t0, t0, 0);
        while now < t0 + Duration::from_secs(1) {
            match next_wake(&s, last, now, FRAME) {
                Wake::Sleep(until) => now = until,
                Wake::Redraw => {
                    last = now;
                    wakes += 1;
                    now += Duration::from_micros(1);
                }
            }
        }
        assert!((58..=62).contains(&wakes), "{wakes}");
    }
}
