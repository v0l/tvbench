use super::*;

impl crate::nav::Screen for LiveView {
    fn grid(&self) -> &FocusGrid {
        &self.grid
    }

    fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        LiveView::press(self, key, env)
    }

    fn show_focus(&mut self, on: bool) {
        self.focus_visible = on;
    }
}

impl Pointable for LiveView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, env: &mut Env) -> bool {
        let moved = self.focus_cell(row, col);
        if moved && env.pointer_focus {
            self.last_focus_row = self.focus_index();
            self.follow = false;
        }
        moved
    }

    fn nav(&mut self, n: Nav, _env: &mut Env) -> bool {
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

    fn key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press(key, env)
    }

    fn scroll(&mut self, _at: (f32, f32), _dx: f32, dy: f32, direct: bool, env: &mut Env) -> bool {
        self.sync_extent();
        self.scroll.set_reduced(env.settings.reduced);
        if direct {
            let moved = self.scroll.scroll_by(ScrollSource::TouchDrag, dy);
            self.last_focus_row = self.focus_index();
            return moved;
        }
        let before = self.scroll.target();
        self.scroll.scroll_to_with(before + dy, crate::ui::wheel_glide());
        if (self.scroll.target() - before).abs() < 0.01 {
            return false;
        }
        self.last_focus_row = self.focus_index();
        true
    }

    fn type_ahead(&mut self, c: char, env: &mut Env) -> bool {
        if c == 'f' && !self.loading {
            return self.toggle_favourite(env);
        }
        self.type_digit(c)
    }

    fn indicator(&self, env: &Env) -> Option<Indicator> {
        let max = (self.metrics().content_height() - self.geo.area.h).max(0.0);
        if max <= 0.0 {
            return None;
        }
        let total = max + self.geo.area.h;
        Some(Indicator {
            start: (self.scroll.offset() / total).clamp(0.0, 1.0),
            size: (self.geo.area.h / total).clamp(0.05, 1.0),
            track: Rect::new(
                env.layout.right() + 20.0,
                self.geo.area.y,
                6.0,
                self.geo.area.h,
            ),
        })
    }
}
