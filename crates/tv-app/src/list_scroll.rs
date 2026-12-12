use std::cell::Cell;

pub struct ListScroll {
    offset: Cell<f32>,
    max: Cell<f32>,
    follow: Cell<bool>,
}

impl Default for ListScroll {
    fn default() -> Self {
        ListScroll {
            offset: Cell::new(0.0),
            max: Cell::new(0.0),
            follow: Cell::new(true),
        }
    }
}

impl ListScroll {
    pub fn follow_focus(&self) {
        self.follow.set(true);
    }

    pub fn following(&self) -> bool {
        self.follow.get()
    }

    pub fn hold(&self) {
        self.follow.set(false);
    }

    pub fn offset(&self) -> f32 {
        self.offset.get()
    }

    pub fn max(&self) -> f32 {
        self.max.get()
    }

    pub fn resolve(&self, target: f32, max: f32) -> f32 {
        self.max.set(max.max(0.0));
        let wanted = if self.follow.get() {
            target
        } else {
            self.offset.get()
        };
        let at = wanted.clamp(0.0, max.max(0.0));
        self.offset.set(at);
        at
    }

    pub fn wheel(&self, delta: f32) -> bool {
        let before = self.offset.get();
        self.follow.set(false);
        let at = (before + delta).clamp(0.0, self.max.get());
        self.offset.set(at);
        (at - before).abs() > f32::EPSILON
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_list_keeps_its_offset_when_the_target_moves() {
        let s = ListScroll::default();
        assert_eq!(s.resolve(120.0, 400.0), 120.0);
        s.hold();
        assert_eq!(s.resolve(300.0, 400.0), 120.0);
        s.follow_focus();
        assert_eq!(s.resolve(300.0, 400.0), 300.0);
    }

    #[test]
    fn the_wheel_clamps_at_both_ends_and_holds_the_list() {
        let s = ListScroll::default();
        s.resolve(0.0, 100.0);
        assert!(s.wheel(500.0));
        assert_eq!(s.offset(), 100.0);
        assert!(!s.following());
        assert!(!s.wheel(10.0));
        assert!(s.wheel(-500.0));
        assert_eq!(s.offset(), 0.0);
    }
}
