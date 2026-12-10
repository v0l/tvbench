use std::collections::HashMap;

use tv_core::input::{Point, TouchPhase};

pub struct TouchSlop {
    radius: f32,
    fingers: HashMap<u64, Anchor>,
}

struct Anchor {
    start: Point,
    left: bool,
}

impl TouchSlop {
    pub fn new(radius: f32) -> Self {
        Self {
            radius,
            fingers: HashMap::new(),
        }
    }

    pub fn set_radius(&mut self, radius: f32) {
        self.radius = radius;
    }

    pub fn filter(&mut self, id: u64, phase: TouchPhase, at: Point) -> Option<(TouchPhase, Point)> {
        match phase {
            TouchPhase::Started => {
                self.fingers.insert(
                    id,
                    Anchor {
                        start: at,
                        left: false,
                    },
                );
                Some((phase, at))
            }
            TouchPhase::Moved => {
                let radius = self.radius;
                let a = self.fingers.get_mut(&id)?;
                if !a.left {
                    let (dx, dy) = (at.x - a.start.x, at.y - a.start.y);
                    if (dx * dx + dy * dy).sqrt() < radius {
                        return None;
                    }
                    a.left = true;
                }
                Some((phase, at))
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let a = self.fingers.remove(&id)?;
                if a.left {
                    Some((phase, at))
                } else {
                    Some((phase, a.start))
                }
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
    fn a_wobbling_tap_ends_where_it_started_and_never_moves() {
        let mut s = TouchSlop::new(20.0);
        assert!(s.filter(1, TouchPhase::Started, p(100.0, 100.0)).is_some());
        assert!(s.filter(1, TouchPhase::Moved, p(110.0, 108.0)).is_none());
        assert!(s.filter(1, TouchPhase::Moved, p(95.0, 112.0)).is_none());
        let end = s.filter(1, TouchPhase::Ended, p(112.0, 110.0)).unwrap();
        assert_eq!(end, (TouchPhase::Ended, p(100.0, 100.0)));
    }

    #[test]
    fn a_real_drag_passes_every_move_once_it_leaves_the_radius() {
        let mut s = TouchSlop::new(20.0);
        s.filter(1, TouchPhase::Started, p(100.0, 100.0));
        assert!(s.filter(1, TouchPhase::Moved, p(100.0, 110.0)).is_none());
        assert!(s.filter(1, TouchPhase::Moved, p(100.0, 140.0)).is_some());
        assert!(s.filter(1, TouchPhase::Moved, p(100.0, 105.0)).is_some());
        let end = s.filter(1, TouchPhase::Ended, p(100.0, 90.0)).unwrap();
        assert_eq!(end.1, p(100.0, 90.0));
    }
}
