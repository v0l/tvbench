use super::*;

impl Surface for DetailsView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> bool {
        if self.closing {
            return false;
        }
        if self.phone.is_some() {
            return self.phone_focus_at(row, col, via);
        }
        if !self.grid.focus_at(row, col) {
            return false;
        }
        self.anim.moved_to(self.grid.focus());
        self.anim.sync(&self.grid, false);
        if via == FocusVia::Key || self.grid.focus().row != self.kids_row() {
            self.scroll_children_to_focus(self.io.env.reduced);
        }
        true
    }

    fn navigate(&mut self, n: glass_bench_core::focus::Nav) -> bool {
        if self.closing {
            return false;
        }
        if let Some(p) = &mut self.phone {
            return p.grid.navigate(n);
        }
        let before = self.grid.focus();
        let moved = self.grid.navigate(n);
        if moved {
            let f = self.grid.focus();
            if f != before {
                self.anim.moved_to(f);
                self.anim.sync(&self.grid, false);
            }
            self.scroll_children_to_focus(self.io.env.reduced);
        }
        moved
    }

    fn press(&mut self, key: Key) -> Reaction {
        self.io.press(key)
    }

    fn scroll(&mut self, at: Point, dx: f32, dy: f32, touch: bool) -> bool {
        if let Some(p) = &mut self.phone {
            return p.scroll_by(dy, touch, self.io.env.layout.scale);
        }
        let d = if dx.abs() >= dy.abs() { dx } else { dy };
        if self.hits.row_at(at.y) != Some(self.kids_row()) && dx.abs() <= dy.abs() {
            return false;
        }
        self.sync_extent(self.io.env.reduced);
        scroll_by(&mut self.xscroll, d, touch)
    }

    fn type_ahead(&mut self, c: char) -> bool {
        let f = self.grid.focus();
        if self.phone.is_some() || f.row != self.kids_row() {
            return false;
        }
        let n = self.children().len();
        let hit = (1..=n)
            .map(|d| (f.col + d) % n)
            .find(|i| self.children()[*i].title.to_lowercase().starts_with(c));
        match hit {
            Some(i) => self.focus_at(self.kids_row(), i, FocusVia::Key),
            None => false,
        }
    }
}

impl PageSurface for DetailsView {
    fn io(&mut self) -> &mut PageIo {
        &mut self.io
    }

    fn apply_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press_key(key, env)
    }

    fn apply_back(&mut self, env: &mut Env) -> Outcome {
        if !self.closing {
            self.start_close(env);
        }
        Outcome::None
    }
}
