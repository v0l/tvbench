use std::cell::{Cell, RefCell, RefMut};

use glass_bench_core::scroll::{ScrollSnapshot, ScrollSource, Scroller};

#[derive(Clone, Debug)]
pub struct ListScroll {
    scroller: RefCell<Scroller>,
    follow: Cell<bool>,
}

impl Default for ListScroll {
    fn default() -> Self {
        ListScroll {
            scroller: RefCell::new(crate::ui::scroller()),
            follow: Cell::new(true),
        }
    }
}

impl ListScroll {
    pub fn scroller(&self) -> RefMut<'_, Scroller> {
        self.scroller.borrow_mut()
    }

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

    pub fn resolve(&self, target: f32, content: f32, view: f32, reduced: bool) -> f32 {
        let mut s = self.scroller.borrow_mut();
        s.set_reduced(reduced);
        s.set_extent(content, view);
        if self.follow.get() {
            s.scroll_to(target);
        }
        s.offset()
    }

    pub fn scroll(&self, delta: f32, touch: bool) -> bool {
        let mut s = self.scroller.borrow_mut();
        self.follow.set(false);
        if touch {
            return s.scroll_by(ScrollSource::TouchDrag, delta);
        }
        let before = s.target();
        s.scroll_to_with(before + delta, crate::ui::wheel_glide());
        s.target() != before
    }

    pub fn step(&self, dt: f32) {
        self.scroller.borrow_mut().step(dt);
    }

    pub fn reset(&self) {
        self.scroller
            .borrow_mut()
            .restore(ScrollSnapshot { offset: 0.0 });
        self.follow.set(true);
    }

    #[cfg(test)]
    fn target(&self) -> f32 {
        self.scroller.borrow().target()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_list_keeps_its_offset_when_the_target_moves() {
        let s = ListScroll::default();
        assert_eq!(s.resolve(120.0, 500.0, 100.0, true), 120.0);
        s.hold();
        assert_eq!(s.resolve(300.0, 500.0, 100.0, true), 120.0);
        s.follow_focus();
        assert_eq!(s.resolve(300.0, 500.0, 100.0, true), 300.0);
    }

    #[test]
    fn the_wheel_clamps_at_both_ends_and_holds_the_list() {
        let s = ListScroll::default();
        s.resolve(0.0, 200.0, 100.0, true);
        assert!(s.scroll(500.0, false));
        assert_eq!(s.target(), 100.0);
        assert!(!s.following());
        assert!(!s.scroll(10.0, false));
        assert!(s.scroll(-500.0, true));
        assert_eq!(s.offset(), 0.0);
    }
}
