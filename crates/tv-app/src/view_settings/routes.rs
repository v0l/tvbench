use glass_bench_core::focus::{FocusGrid, Key, Nav};
use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_widgets::settings::Page;

use crate::app::Env;
use crate::layout::Layout;
use crate::page::{Deferred, PageIo, PageSurface};
use crate::settings_registry::CategoryId;
use crate::view_home::Outcome;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::Point;
use glass_bench_core::router::{Hits, Reaction, Surface};
use glass_bench_core::scroll::FocusVia;
use glass_bench_core::scroll::Scroller;

use super::{Level, SettingsView, TOP, UNIT};

const TYPE_AHEAD_SECS: f32 = 1.2;

fn key_event(key: Key) -> Option<KeyName> {
    match key {
        Key::Up => Some(KeyName::Up),
        Key::Down => Some(KeyName::Down),
        Key::Left => Some(KeyName::Left),
        Key::Right => Some(KeyName::Right),
        Key::Select => Some(KeyName::Enter),
        _ => None,
    }
}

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
        self.cat = i;
        self.show_page(env, Page::Categories);
        self.focus_cell(env, i, 0);
        true
    }

    pub fn goto(&mut self, pref: super::Pref, env: &mut Env) -> bool {
        let Some(cat) = crate::settings_registry::category_of(pref) else {
            return false;
        };
        let Some(i) = self.cats_list.iter().position(|c| *c == cat) else {
            return false;
        };
        let Some(path) = self.path_for(pref).map(str::to_string) else {
            return false;
        };
        let page = path.split('/').next().unwrap_or_default().to_string();
        self.cat = i;
        self.show_page(env, Page::Path(page.clone()));
        let row = match self.cells.iter().position(|c| c.path == path) {
            Some(r) => r,
            None => {
                let at = self
                    .screen
                    .model
                    .page(&page)
                    .and_then(|(_, rows)| {
                        let leaf = path.rsplit('/').next().unwrap_or_default();
                        rows.iter().position(|r| r.id == leaf)
                    })
                    .unwrap_or(0);
                self.cells
                    .iter()
                    .rposition(|c| c.page_index <= at)
                    .unwrap_or(0)
            }
        };
        self.focus_cell(env, row, 0);
        self.remember();
        true
    }

    fn show_page(&mut self, env: &Env, page: Page) {
        self.screen.picker = None;
        self.screen.page = page;
        self.unblur(env);
        self.frame(env, 0.0);
        self.refresh_cells();
        self.last_page = (self.screen.page.clone(), None);
    }

    pub fn open_category(&mut self, index: usize, env: &mut Env) -> Outcome {
        if index >= self.cats_list.len() {
            return Outcome::None;
        }
        self.remember();
        if index == self.cat && self.level() == Level::Rows && self.screen.picker.is_none() {
            return Outcome::None;
        }
        self.cat = index;
        self.show_page(env, Page::Categories);
        self.enter_rows(env)
    }

    pub fn enter_rows(&mut self, env: &mut Env) -> Outcome {
        if self.level() == Level::Rows {
            return Outcome::None;
        }
        let Some(cat) = self.screen.model.categories().get(self.cat) else {
            return Outcome::None;
        };
        let page = Page::Path(cat.id.clone());
        self.show_page(env, page);
        let (row, col) = self.memo.get(&self.category()).copied().unwrap_or((0, 0));
        let row = row.min(self.cells.len().saturating_sub(1));
        self.focus_cell(env, row, col);
        Outcome::None
    }

    pub fn enter_rows_now(&mut self, env: &mut Env) {
        self.enter_rows(env);
    }

    pub fn carry_over(&mut self, old: &SettingsView, env: &mut Env) {
        self.memo = old
            .memo
            .iter()
            .map(|(k, v)| (*k, (v.0, if *k == CategoryId::Sources { 0 } else { v.1 })))
            .collect();
        let cat = old.category();
        let Some(i) = self.cats_list.iter().position(|c| *c == cat) else {
            return;
        };
        self.cat = i;
        let focus = old.grid.focus();
        self.show_page(env, old.screen.page.clone());
        let row = focus.row.min(self.cells.len().saturating_sub(1));
        let col = if cat == CategoryId::Sources {
            0
        } else {
            focus.col
        };
        self.focus_cell(env, row, col);
    }

    pub fn focus_cell_at(&mut self, row: usize, col: usize, env: &mut Env) {
        if row < self.cats_list.len() {
            self.cat = row;
            self.show_page(env, Page::Categories);
            self.focus_cell(env, row, col);
        }
    }

    fn remember(&mut self) {
        if self.level() != Level::Rows || self.screen.picker.is_some() {
            return;
        }
        let f = self.grid.focus();
        self.memo.insert(self.category(), (f.row, f.col));
    }

    pub fn back(&mut self, env: &mut Env) -> Outcome {
        self.restore_focus();
        let had_picker = self.screen.picker.is_some();
        let prev = self.focused_path();
        if self.screen.back() {
            self.finish_page_change(env, prev, had_picker);
            return Outcome::None;
        }
        Outcome::Back
    }

    pub fn press_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        let tapped = self.pending_category.take();
        if let Some(index) = tapped
            && key == Key::Select
            && self.category_column_beside_rows()
        {
            return self.open_category(index, env);
        }
        self.restore_focus();
        if key == Key::Up && self.grid.focus().row == 0 {
            return Outcome::FocusMenu;
        }
        if matches!(key, Key::Up | Key::Down)
            || (matches!(key, Key::Left | Key::Right) && self.focused_cell_len() > 1)
        {
            let mut g = self.grid.clone();
            let before = g.focus();
            g.press(key);
            let f = g.focus();
            if f != before {
                self.queue.push(Event::Key {
                    key: KeyName::Other,
                    down: true,
                    mods: Mods::default(),
                    repeat: false,
                });
                self.move_focus(env, f.row, f.col);
                self.remember();
            }
            return Outcome::None;
        }
        if key == Key::Right && self.level() == Level::Column {
            return self.enter_rows(env);
        }
        if key == Key::Left && self.level() == Level::Column {
            return Outcome::None;
        }
        let Some(name) = key_event(key) else {
            return Outcome::None;
        };
        let prev = self.focused_path();
        self.last_row_path = prev.clone();
        let had_picker = self.screen.picker.is_some();
        let was = self.screen.page.clone();
        self.feed(
            env,
            [true, false]
                .into_iter()
                .map(|down| Event::Key {
                    key: name,
                    down,
                    mods: Mods::default(),
                    repeat: false,
                })
                .collect(),
        );
        let out = self.apply_changes(env);
        if self.screen.page != was || self.screen.picker.is_some() != had_picker {
            self.finish_page_change(env, prev, had_picker);
        } else if self.focus_is_in_the_other_pane() {
            self.follow_focus_into_the_category_list(env);
        }
        self.remember();
        out
    }

    fn follow_focus_into_the_category_list(&mut self, env: &mut Env) {
        if let Some(row) = self
            .cells
            .iter()
            .position(|c| Some(&c.path) == self.last_row_path.as_ref())
        {
            self.memo.insert(self.category(), (row, 0));
        }
        let kept = self.cat;
        self.show_page(env, Page::Categories);
        self.cat = kept;
        self.focus_cell(env, kept, 0);
    }

    pub(super) fn finish_page_change(
        &mut self,
        env: &mut Env,
        prev: Option<String>,
        had_picker: bool,
    ) {
        let kept = self.cat;
        self.frame(env, 0.0);
        self.refresh_cells();
        if matches!(self.screen.page, Page::Categories) {
            self.cat = kept;
        }
        let row = if self.screen.picker.is_some() {
            self.screen
                .model
                .picker(self.screen.picker.as_deref().unwrap_or_default())
                .map(|(_, _, selected)| selected)
                .unwrap_or(0)
        } else {
            match &self.screen.page {
                Page::Categories => self.cat,
                Page::Path(p) => {
                    if let Some(i) = self
                        .screen
                        .model
                        .categories()
                        .iter()
                        .position(|c| &c.id == p)
                    {
                        self.cat = i;
                    }
                    let wanted = if had_picker { prev.as_deref() } else { None };
                    match wanted.and_then(|w| self.cells.iter().position(|c| c.path == w)) {
                        Some(r) => r,
                        None => self.memo.get(&self.category()).map(|m| m.0).unwrap_or(0),
                    }
                }
            }
        };
        let row = row.min(self.cells.len().saturating_sub(1));
        self.focus_cell(env, row, 0);
    }
}

impl crate::nav::Screen for SettingsView {
    fn grid(&self) -> &FocusGrid {
        self.active_grid()
    }

    fn show_focus(&mut self, on: bool) {
        if on {
            self.restore_focus();
        } else {
            self.blur();
        }
    }
}

impl Surface for SettingsView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, _via: FocusVia) -> bool {
        let env = self.io.env;
        self.pending_category = None;
        let before = (self.grid.focus(), self.blurred);
        self.focus_cell_hover(&env, row, col);
        self.remember();
        if self.level() == Level::Column {
            self.cat = self.grid.focus().row.min(self.cats_list.len() - 1);
        }
        before != (self.grid.focus(), self.blurred)
    }

    fn navigate(&mut self, n: Nav) -> bool {
        self.pending_category = None;
        let env = self.io.env;
        let mut g = self.grid.clone();
        let before = g.focus();
        if !g.navigate(n) || g.focus() == before {
            return false;
        }
        let f = g.focus();
        self.move_focus(&env, f.row, f.col);
        self.remember();
        true
    }

    fn press(&mut self, key: Key) -> Reaction {
        self.io.press(key)
    }

    fn select_tab(&mut self, index: usize) -> bool {
        if index >= self.cats_list.len() || !self.category_column_beside_rows() {
            return false;
        }
        self.pending_category = Some(index);
        self.io.defer(Deferred::Key(Key::Select));
        true
    }

    fn type_ahead(&mut self, c: char) -> bool {
        self.io.defer(Deferred::TypeAhead(c));
        true
    }

    fn scroll(&mut self, _at: Point, _dx: f32, dy: f32, _touch: bool) -> bool {
        let env = self.io.env;
        let list = self.screen.list_id();
        let before = self.ui.offset(list);
        let inside = self.ui.responses.get(list).rect;
        let p = Point {
            x: inside.x + inside.w * 0.5,
            y: inside.y + inside.h * 0.5,
        };
        self.feed(
            &env,
            vec![
                Event::PointerMoved(p),
                Event::Wheel {
                    dx: 0.0,
                    dy: -dy / UNIT,
                    lines: false,
                    mods: Mods::default(),
                },
            ],
        );
        self.ui.offset(list) != before
    }
}

impl PageSurface for SettingsView {
    fn io(&mut self) -> &mut PageIo {
        &mut self.io
    }

    fn apply_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press_key(key, env)
    }

    fn apply_back(&mut self, env: &mut Env) -> Outcome {
        self.back(env)
    }

    fn apply_type_ahead(&mut self, c: char, env: &mut Env) {
        if self.t - self.typed_at > TYPE_AHEAD_SECS {
            self.query.clear();
        }
        self.typed_at = self.t;
        self.query.push(c);
        self.find(&self.query.clone(), env);
    }

    fn scroll_bar(&self, lay: &Layout) -> Option<(&Scroller, Rect)> {
        let sc = self.ui.scroller(self.screen.list_id())?;
        let view = sc.viewport() * UNIT;
        Some((
            sc,
            Rect::new(lay.right(), TOP, 60.0, (view - 40.0).max(1.0)),
        ))
    }
}
