use tv_core::focus::{FocusGrid, Key};
use tv_core::geom::Rect;

use crate::app::Env;
use crate::pointer::{Hits, Pointable};
use crate::view_home::Outcome;

use super::{COLUMN_BASE, CONTENT_TOP, HELP_GAP, HELP_H, Level, SettingsView};

const TYPE_AHEAD_SECS: f32 = 1.2;

impl SettingsView {
    pub fn find(&mut self, query: &str, env: &mut Env) -> bool {
        let hits = {
            let label = |p| {
                let (l, _, h) = self.data(p, env);
                (l, h)
            };
            crate::settings_rows::search(&self.ctx, &label, query)
        };
        match hits.first() {
            Some((pref, _)) => self.goto(*pref, env),
            None => false,
        }
    }

    pub fn open_path(&mut self, path: &str, env: &mut Env) -> bool {
        if let Some(pref) = crate::settings_rows::pref_at(path, &self.ctx) {
            return self.goto(pref, env);
        }
        let Some(cat) = crate::settings_rows::category_at(path, &self.ctx) else {
            return false;
        };
        let Some(i) = self.cats_list.iter().position(|c| *c == cat) else {
            return false;
        };
        self.select_category(i, env);
        self.cats.set_focus(i, 0);
        self.level = Level::Column;
        let g = self.cats.clone();
        self.anim.sync(&g, true);
        true
    }
}

impl crate::nav::Screen for SettingsView {
    fn grid(&self) -> &FocusGrid {
        self.active_grid()
    }

    fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        SettingsView::press(self, key, env)
    }

    fn show_focus(&mut self, on: bool) {
        if on {
            let g = self.active_grid().clone();
            self.anim.sync(&g, false);
        } else {
            let g = self.active_grid().clone();
            self.anim.blur(&g);
        }
    }
}

impl Pointable for SettingsView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, env: &mut Env) -> bool {
        if row >= COLUMN_BASE {
            let i = row - COLUMN_BASE;
            if i >= self.cats_list.len() {
                return false;
            }
            let changed = self.level != Level::Column || self.cat != i;
            self.select_category(i, env);
            self.level = Level::Column;
            self.cats.set_focus(i, 0);
            self.anim.moved_to(self.cats.focus());
            let g = self.cats.clone();
            self.anim.sync(&g, false);
            return changed;
        }
        let before = (self.level, self.grid.focus());
        if !self.grid.focus_at(row, col) && self.grid.focus().row != row {
            return false;
        }
        self.level = Level::Rows;
        self.remember();
        self.anim.moved_to(self.grid.focus());
        let g = self.grid.clone();
        self.anim.sync(&g, false);
        before != (self.level, self.grid.focus())
    }

    fn nav(&mut self, n: tv_core::focus::Nav, _env: &mut Env) -> bool {
        let level = self.level;
        let before = self.active_grid().focus();
        let moved = match level {
            Level::Column => self.cats.navigate(n),
            Level::Rows => self.grid.navigate(n),
        };
        if moved && self.active_grid().focus() != before {
            if level == Level::Column {
                self.cat = self.cats.focus().row;
                self.rebuild();
            } else {
                self.remember();
            }
            let f = self.active_grid().focus();
            self.anim.moved_to(f);
            let g = self.active_grid().clone();
            self.anim.sync(&g, false);
            self.reveal_focus = true;
        }
        moved
    }

    fn key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press(key, env)
    }

    fn type_ahead(&mut self, c: char, env: &mut Env) -> bool {
        if self.t - self.typed_at > TYPE_AHEAD_SECS {
            self.query.clear();
        }
        self.typed_at = self.t;
        self.query.push(c);
        self.find(&self.query.clone(), env)
    }

    fn scroll(&mut self, _at: (f32, f32), _dx: f32, dy: f32, direct: bool, env: &mut Env) -> bool {
        let before = self.scroll.target();
        let to = (before + dy).clamp(0.0, self.scroll.max_offset());
        if to == before {
            return false;
        }
        self.glide_to(to, direct || env.settings.reduced);
        true
    }

    fn indicator(&self, env: &Env) -> Option<crate::pointer::Indicator> {
        if self.scroll.max_offset() <= 0.0 {
            return None;
        }
        let view = env.layout.h - CONTENT_TOP - HELP_H - HELP_GAP;
        let total = self.scroll.max_offset() + view;
        Some(crate::pointer::Indicator {
            start: (self.scroll.offset() / total).clamp(0.0, 1.0),
            size: (view / total).clamp(0.05, 1.0),
            track: Rect::new(env.layout.right() + 56.0, CONTENT_TOP, 6.0, view - 40.0),
        })
    }
}

