use super::*;
use crate::page::{PageIo, PageSurface};
use glass_bench_core::input::Point;
use glass_bench_core::router::{Reaction, Surface};
use glass_bench_core::scroll::FocusVia;

impl crate::nav::Screen for LiveView {
    fn grid(&self) -> &FocusGrid {
        &self.grid
    }

    fn show_focus(&mut self, on: bool) {
        self.focus_visible = on;
    }
}

impl Surface for LiveView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> bool {
        let moved = self.focus_cell(row, col);
        if moved && via != FocusVia::Key {
            self.last_focus_row = self.focus_index();
            self.follow = false;
            let focus = (
                self.model.focus_row(),
                self.model.focus_time(),
                self.chips_focus,
            );
            if let Some(p) = self.phone.as_mut() {
                p.keep_in_place(focus);
            }
        }
        moved
    }

    fn navigate(&mut self, n: Nav) -> bool {
        match n {
            Nav::Tab(_) if !self.stacked && !self.loading && self.model.count() > 0 => {
                self.toggle_view();
                true
            }
            Nav::Jump(Jump::PageUp) => {
                self.page(false);
                true
            }
            Nav::Jump(Jump::PageDown) => {
                self.page(true);
                true
            }
            Nav::Jump(Jump::First) | Nav::Jump(Jump::RowStart) => {
                self.chips_focus = false;
                self.model.jump_to_row(0);
                self.prog_sel = 0;
                self.sync_grid();
                true
            }
            Nav::Jump(Jump::Last) | Nav::Jump(Jump::RowEnd) => {
                self.chips_focus = false;
                let last = self.model.count().saturating_sub(1);
                self.model.jump_to_row(last);
                self.prog_sel = self.programme_events().len().saturating_sub(1);
                self.sync_grid();
                true
            }
            _ => false,
        }
    }

    fn press(&mut self, key: Key) -> Reaction {
        self.io.press(key)
    }

    fn scroll(&mut self, at: Point, dx: f32, dy: f32, touch: bool) -> bool {
        if self.phone.is_some() {
            return self.phone_scroll(at, dx, dy, touch);
        }
        self.sync_extent();
        self.scroll.set_reduced(self.io.env.reduced);
        if touch {
            let moved = self.scroll.scroll_by(ScrollSource::TouchDrag, dy);
            self.last_focus_row = self.focus_index();
            return moved;
        }
        let before = self.scroll.target();
        self.scroll
            .scroll_to_with(before + dy, crate::ui::wheel_glide());
        if (self.scroll.target() - before).abs() < 0.01 {
            return false;
        }
        self.last_focus_row = self.focus_index();
        true
    }

    fn type_ahead(&mut self, c: char) -> bool {
        if c == 'f' && !self.loading {
            self.io.defer(crate::page::Deferred::TypeAhead(c));
            return true;
        }
        self.type_digit(c)
    }
}

impl PageSurface for LiveView {
    fn io(&mut self) -> &mut PageIo {
        &mut self.io
    }

    fn apply_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press_key(key, env)
    }

    fn apply_back(&mut self, env: &mut Env) -> Outcome {
        LiveView::back(self, env)
    }

    fn apply_type_ahead(&mut self, _c: char, env: &mut Env) {
        self.toggle_favourite(env);
    }

    fn scroll_bar(&self, lay: &crate::layout::Layout) -> Option<(&Scroller, Rect)> {
        if self.phone.is_some() {
            return None;
        }
        let area = self.geo.area;
        Some((
            &self.scroll,
            Rect::new(lay.right() - 16.0, area.y, 40.0, area.h),
        ))
    }
}
