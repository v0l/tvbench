use glass_bench_core::input::Point;

pub const REHOVER_SECS: f32 = 0.7;
const NOISE_SLOP_PX: f32 = 6.0;
const MOTION_BURST_SECS: f32 = REHOVER_SECS;

#[derive(Default)]
pub struct HoverGuard {
    anchor: Option<Point>,
    last_motion: Option<f32>,
    rehover: f32,
}

impl HoverGuard {
    pub fn key_pressed(&mut self, pointer: Point) {
        self.anchor = Some(pointer);
        self.last_motion = None;
    }

    pub fn pointer_acted(&mut self) {
        self.anchor = None;
    }

    pub fn keyboard_owns_focus(&self) -> bool {
        self.anchor.is_some()
    }

    pub fn is_noise(&mut self, p: Point, now: f32) -> bool {
        let Some(a) = self.anchor else {
            return false;
        };
        let burst = self
            .last_motion
            .is_some_and(|t| now - t < MOTION_BURST_SECS);
        self.last_motion = Some(now);
        if !burst && (a.x - p.x).hypot(a.y - p.y) < NOISE_SLOP_PX {
            self.anchor = Some(p);
            return true;
        }
        self.anchor = None;
        false
    }

    pub fn content_moved(&mut self) {
        self.rehover = REHOVER_SECS;
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        if self.rehover > 0.0 {
            self.rehover -= dt;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    #[test]
    fn jitter_after_a_key_is_noise_and_a_real_move_is_not() {
        let mut g = HoverGuard::default();
        g.key_pressed(at(100.0, 100.0));
        assert!(g.is_noise(at(102.0, 101.0), 1.0));
        assert!(g.keyboard_owns_focus());
        assert!(g.is_noise(at(103.0, 101.0), 3.0));
        assert!(!g.is_noise(at(200.0, 100.0), 5.0));
        assert!(!g.keyboard_owns_focus());
    }

    #[test]
    fn a_burst_of_motion_is_never_noise() {
        let mut g = HoverGuard::default();
        g.key_pressed(at(0.0, 0.0));
        assert!(g.is_noise(at(1.0, 0.0), 1.0));
        assert!(!g.is_noise(at(2.0, 0.0), 1.1));
    }

    #[test]
    fn rehover_runs_for_its_window_then_stops() {
        let mut g = HoverGuard::default();
        assert!(!g.tick(0.1));
        g.content_moved();
        assert!(g.tick(0.5));
        assert!(g.tick(0.5));
        assert!(!g.tick(0.1));
    }
}
