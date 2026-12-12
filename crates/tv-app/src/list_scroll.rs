use std::cell::{Cell, RefCell};

use glass_bench_core::scroll::{ScrollConfig, ScrollSource, Scroller};

pub struct ListScroll {
    scroller: RefCell<Scroller>,
    follow: Cell<bool>,
}

fn instant() -> Scroller {
    let mut s = Scroller::new(ScrollConfig::default());
    s.set_reduced(true);
    s
}

impl Default for ListScroll {
    fn default() -> Self {
        ListScroll {
            scroller: RefCell::new(instant()),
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
        self.scroller.borrow().offset()
    }

    pub fn max(&self) -> f32 {
        self.scroller.borrow().max()
    }

    pub fn resolve(&self, target: f32, max: f32) -> f32 {
        let mut s = self.scroller.borrow_mut();
        s.set_extent(max.max(0.0), 0.0);
        if self.follow.get() {
            s.scroll_to(target);
        }
        s.offset()
    }

    pub fn wheel(&self, delta: f32) -> bool {
        self.follow.set(false);
        self.scroller
            .borrow_mut()
            .scroll_by(ScrollSource::Wheel, delta)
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
