use std::collections::HashMap;

use tv_core::input::{Point, TouchPhase};

const EDGE_FRACTION: f32 = 0.04;
const SWIPE_FRACTION: f32 = 0.12;
const TAP_SLOP: f32 = 30.0;
const TAP_SECONDS: f32 = 0.5;

struct Finger {
    start: Point,
    at: f32,
    from_edge: bool,
    moved: bool,
    fired: bool,
}

#[derive(Default)]
pub struct TouchBack {
    fingers: HashMap<u64, Finger>,
    two_started: Option<f32>,
    two_fired: bool,
}

impl TouchBack {
    pub fn touch(&mut self, id: u64, phase: TouchPhase, at: Point, width: f32, now: f32) -> bool {
        match phase {
            TouchPhase::Started => {
                self.fingers.insert(
                    id,
                    Finger {
                        start: at,
                        at: now,
                        from_edge: at.x <= width * EDGE_FRACTION,
                        moved: false,
                        fired: false,
                    },
                );
                if self.fingers.len() == 2 {
                    self.two_started = Some(now);
                    self.two_fired = false;
                } else if self.fingers.len() > 2 {
                    self.two_started = None;
                }
                false
            }
            TouchPhase::Moved => {
                let two = self.fingers.len() == 2;
                let Some(f) = self.fingers.get_mut(&id) else {
                    return false;
                };
                let dx = at.x - f.start.x;
                let dy = at.y - f.start.y;
                if dx.abs() > TAP_SLOP || dy.abs() > TAP_SLOP {
                    f.moved = true;
                }
                if two && f.moved {
                    self.two_started = None;
                }
                if f.from_edge && !f.fired && dx > width * SWIPE_FRACTION && dx.abs() > dy.abs() * 2.0
                {
                    f.fired = true;
                    return true;
                }
                false
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let was_two = self.fingers.len() == 2;
                let finger = self.fingers.remove(&id);
                if phase == TouchPhase::Ended
                    && was_two
                    && !self.two_fired
                    && let (Some(started), Some(f)) = (self.two_started, finger)
                    && !f.moved
                    && now - started <= TAP_SECONDS
                    && now - f.at <= TAP_SECONDS
                {
                    self.two_fired = true;
                    return true;
                }
                if self.fingers.is_empty() {
                    self.two_started = None;
                }
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    #[test]
    fn a_swipe_in_from_the_left_edge_goes_back_once() {
        let mut t = TouchBack::default();
        assert!(!t.touch(1, TouchPhase::Started, p(5.0, 500.0), 2000.0, 0.0));
        assert!(!t.touch(1, TouchPhase::Moved, p(100.0, 505.0), 2000.0, 0.1));
        assert!(t.touch(1, TouchPhase::Moved, p(300.0, 510.0), 2000.0, 0.2));
        assert!(!t.touch(1, TouchPhase::Moved, p(500.0, 510.0), 2000.0, 0.3));
        assert!(!t.touch(1, TouchPhase::Ended, p(500.0, 510.0), 2000.0, 0.4));
    }

    #[test]
    fn a_swipe_from_the_middle_does_not_go_back() {
        let mut t = TouchBack::default();
        t.touch(1, TouchPhase::Started, p(800.0, 500.0), 2000.0, 0.0);
        assert!(!t.touch(1, TouchPhase::Moved, p(1500.0, 500.0), 2000.0, 0.2));
    }

    #[test]
    fn a_vertical_drag_from_the_edge_does_not_go_back() {
        let mut t = TouchBack::default();
        t.touch(1, TouchPhase::Started, p(5.0, 100.0), 2000.0, 0.0);
        assert!(!t.touch(1, TouchPhase::Moved, p(300.0, 900.0), 2000.0, 0.2));
    }

    #[test]
    fn a_two_finger_tap_goes_back() {
        let mut t = TouchBack::default();
        t.touch(1, TouchPhase::Started, p(800.0, 500.0), 2000.0, 0.0);
        t.touch(2, TouchPhase::Started, p(900.0, 500.0), 2000.0, 0.02);
        assert!(t.touch(2, TouchPhase::Ended, p(900.0, 500.0), 2000.0, 0.1));
        assert!(!t.touch(1, TouchPhase::Ended, p(800.0, 500.0), 2000.0, 0.11));
    }

    #[test]
    fn a_two_finger_drag_does_not_go_back() {
        let mut t = TouchBack::default();
        t.touch(1, TouchPhase::Started, p(800.0, 500.0), 2000.0, 0.0);
        t.touch(2, TouchPhase::Started, p(900.0, 500.0), 2000.0, 0.02);
        t.touch(1, TouchPhase::Moved, p(800.0, 800.0), 2000.0, 0.1);
        assert!(!t.touch(2, TouchPhase::Ended, p(900.0, 500.0), 2000.0, 0.2));
    }

    #[test]
    fn a_single_tap_does_not_go_back() {
        let mut t = TouchBack::default();
        t.touch(1, TouchPhase::Started, p(800.0, 500.0), 2000.0, 0.0);
        assert!(!t.touch(1, TouchPhase::Ended, p(800.0, 500.0), 2000.0, 0.1));
    }
}
