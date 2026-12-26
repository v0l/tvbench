use crate::theme::Hue;
use glass_bench_core::control::Control;
use glass_bench_core::focus::{FocusGrid, RowSpec};
use glass_bench_core::input::{Event, Point};
use glass_bench_core::scale::MIN_TOUCH_DP;
use glass_bench_core::settings::RowKind;
use glass_bench_core::{Rect, Scale};
use glass_bench_render::Painter;
use glass_bench_ui::Surface;
use glass_bench_widgets::settings::{Page, category_id, option_id, row_id};
use glass_bench_widgets::{Align, Id, Query, Responses, Space, Tree};

use crate::measure::SharedMeasure;
use crate::page::Ambient;
use crate::stage::Stage;
use crate::ui;

use super::{BOTTOM, Card, Cell, Change, SOURCE_BUTTONS, SettingsView, TOP, UNIT, look_for};

const BUTTON_H: f32 = 48.0;
const SETTLE_FRAMES: usize = 240;

fn origin(env: &impl Ambient) -> (f32, f32) {
    (env.layout().col_x(), TOP)
}

fn source_button_row(t: &mut Tree, card: &Card, id: Id, live: bool) {
    let labels = [
        "Edit",
        "Test",
        if card.enabled { "Disable" } else { "Enable" },
        "Up",
        if card.confirming { "Confirm" } else { "Remove" },
    ];
    t.row()
        .flex(1.0)
        .gap(Space::Sm)
        .align(Align::Center)
        .surface(Surface::Row);
    for (c, label) in labels.iter().enumerate() {
        let b = t
            .button(id.index(c as u32), label)
            .flex(1.0)
            .min_w(MIN_TOUCH_DP)
            .h(BUTTON_H);
        if !live {
            b.passive();
        }
    }
    t.end();
}

impl SettingsView {
    fn area(&self, env: &impl Ambient) -> (f32, f32) {
        (
            env.layout().col_w(),
            (env.layout().h - TOP - BOTTOM).max(120.0),
        )
    }

    pub(super) fn frame(&mut self, env: &impl Ambient, dt: f32) {
        let (w, h) = self.area(env);
        self.ui.scale = Scale {
            factor: UNIT,
            width_dp: w / UNIT,
            height_dp: h / UNIT,
        };
        self.ui.reduced = env.reduced();
        let key = (
            env.high_contrast(),
            super::settings_anchor(env, self.list_span).to_bits(),
        );
        if key != self.look_key {
            self.look_key = key;
            self.ui.look = look_for(env, self.list_span);
        }
        let wide = glass_bench_core::settings::layout_for_size(w / UNIT, h / UNIT)
            == glass_bench_core::settings::Layout::Columns;
        self.screen.set_columns(wide);
        self.screen.set_peek(self.cat);
        let events = std::mem::take(&mut self.queue);
        let opens: Vec<(Id, super::Pref)> = self
            .prefs
            .iter()
            .filter(|(_, p)| {
                crate::settings_registry::kind_of(*p) == Some(crate::settings_registry::Kind::Open)
            })
            .map(|(path, p)| (row_id(path), *p))
            .collect();
        let mut opened = Vec::new();
        let live = !self.previewing();
        let screen = &mut self.screen;
        let cards = &self.cards;
        let mut build = |t: &mut Tree, r: &Responses, q: &Query| {
            if let Some((_, p)) = opens.iter().find(|(id, _)| r.acted(*id)) {
                opened.push(*p);
            } else {
                screen.apply(r);
            }
            let rows = screen.row_count();
            let win = q.window(screen.list_id(), rows, screen.pitch());
            screen.build_with(t, win, &mut |t, row, id| {
                if let Some(card) = cards.iter().find(|c| c.row == row.id) {
                    source_button_row(t, card, id, live);
                }
            });
        };
        SharedMeasure::begin_frame();
        self.ui
            .frame(&mut self.nav, &events, dt, &mut SharedMeasure, &mut build);
        self.pitch = self.screen.pitch();
        self.ui.set_end_anchor(self.screen.list_id(), true);
        let (x, y) = origin(env);
        self.list_rect = Rect::new(x, y, w, h);
        let view = self.rows_viewport();
        if view > 0.0 {
            self.list_span = (self.rows_top(), view);
        }
        for p in opened {
            self.changes.push(Change::Open(p));
        }
        for e in std::mem::take(&mut self.screen.events) {
            self.changes.push(Change::Setting(e));
        }
        self.collect_card_presses();
    }

    fn collect_card_presses(&mut self) {
        let Page::Path(p) = &self.screen.page else {
            return;
        };
        for card in &self.cards {
            let id = row_id(&format!("{p}/{}", card.row));
            for c in 0..SOURCE_BUTTONS {
                if self.ui.responses.acted(id.index(c as u32)) {
                    self.changes.push(Change::Card {
                        id: card.id.clone(),
                        col: c,
                    });
                }
            }
        }
    }

    pub(super) fn cells_of_page(&self) -> Vec<Cell> {
        let mut out = Vec::new();
        if let Some(picker) = &self.screen.picker {
            let n = self
                .screen
                .model
                .picker(picker)
                .map(|(_, o, _)| o.len())
                .unwrap_or(0);
            for i in 0..n {
                out.push(Cell {
                    page_index: i,
                    ids: vec![option_id(i)],
                    path: String::new(),
                });
            }
            return out;
        }
        match &self.screen.page {
            Page::Categories => {
                for (i, c) in self.screen.model.categories().iter().enumerate() {
                    out.push(Cell {
                        page_index: i,
                        ids: vec![category_id(i)],
                        path: c.id.clone(),
                    });
                }
            }
            Page::Path(p) => {
                let Some((_, rows)) = self.screen.model.page(p) else {
                    return out;
                };
                for (i, r) in rows.iter().enumerate() {
                    let path = format!("{p}/{}", r.id);
                    let id = row_id(&path);
                    match &r.kind {
                        RowKind::Heading | RowKind::Info(_) => {}
                        RowKind::Custom => out.push(Cell {
                            page_index: i,
                            ids: (0..SOURCE_BUTTONS).map(|c| id.index(c as u32)).collect(),
                            path,
                        }),
                        _ => out.push(Cell {
                            page_index: i,
                            ids: vec![id],
                            path,
                        }),
                    }
                }
            }
        }
        out
    }

    pub(super) fn refresh_cells(&mut self) {
        self.cells = self.cells_of_page();
        let mut grid = FocusGrid::new(
            self.cells
                .iter()
                .map(|c| RowSpec::strip(c.ids.len()))
                .collect(),
        );
        let at = if self.blurred {
            self.remembered_focus.and_then(|id| self.locate(id))
        } else {
            self.ui.focus().and_then(|id| self.locate(id))
        };
        if let Some((row, col)) = at {
            grid.set_focus(row, col);
        }
        self.grid = grid;
        if matches!(self.screen.page, Page::Categories)
            && self.screen.picker.is_none()
            && let Some((row, _)) = at
        {
            self.cat = row.min(self.cats_list.len().saturating_sub(1));
        }
    }

    fn locate(&self, id: Id) -> Option<(usize, usize)> {
        for (row, c) in self.cells.iter().enumerate() {
            if let Some(col) = c.ids.iter().position(|i| *i == id) {
                return Some((row, col));
            }
        }
        None
    }

    pub(super) fn focused_path(&self) -> Option<String> {
        let (row, _) = self.locate(self.focus_id()?)?;
        Some(self.cells[row].path.clone())
    }

    pub(super) fn focused_cell_len(&self) -> usize {
        self.cells
            .get(self.grid.focus().row)
            .map(|c| c.ids.len())
            .unwrap_or(0)
    }

    fn focus_id(&self) -> Option<Id> {
        if self.blurred {
            self.remembered_focus
        } else {
            self.ui.focus()
        }
    }

    pub(super) fn publish_hits(&mut self) {
        self.hits.begin();
        let (x, y) = (self.list_rect.x, self.list_rect.y);
        let (clip_list, _) = self.nav_list();
        let list = self.ui.responses.get(clip_list).rect;
        let clip = Rect::new(
            x + list.x * UNIT,
            y + list.y * UNIT,
            list.w * UNIT,
            list.h * UNIT,
        );
        for (row, c) in self.cells.iter().enumerate() {
            for (col, id) in c.ids.iter().enumerate() {
                let r = self.ui.responses.get(*id).rect;
                if r.w <= 0.0 || r.h <= 0.0 {
                    continue;
                }
                self.hits.item(
                    Rect::new(x + r.x * UNIT, y + r.y * UNIT, r.w * UNIT, r.h * UNIT),
                    Some(clip),
                    row,
                    col,
                );
            }
        }
        if !self.category_column_beside_rows() {
            return;
        }
        let column = self.ui.responses.get(self.screen.category_list_id()).rect;
        let clip = Rect::new(
            x + column.x * UNIT,
            y + column.y * UNIT,
            column.w * UNIT,
            column.h * UNIT,
        );
        for i in 0..self.cats_list.len() {
            let r = self.ui.responses.get(category_id(i)).rect;
            let whole = Rect::new(x + r.x * UNIT, y + r.y * UNIT, r.w * UNIT, r.h * UNIT);
            if let Some(shown) = whole.intersect(&clip) {
                self.hits.tab(shown, i);
            }
        }
    }

    pub(super) fn category_column_beside_rows(&self) -> bool {
        self.screen.columns && !self.previewing()
    }

    pub(super) fn feed(&mut self, env: &impl Ambient, events: Vec<Event>) {
        self.queue.extend(events);
        self.frame(env, 0.0);
        self.refresh_cells();
    }

    pub(super) fn focus_cell_hover(&mut self, env: &impl Ambient, row: usize, col: usize) -> bool {
        let Some(c) = self.cells.get(row) else {
            return false;
        };
        let Some(id) = c.ids.get(col.min(c.ids.len() - 1)).copied() else {
            return false;
        };
        if self.ui.focus() == Some(id) && !self.blurred {
            return false;
        }
        self.blurred = false;
        self.ui.set_focus(id);
        let rect = self.ui.responses.get(id).rect;
        if rect.w > 0.0 {
            let (cx, cy) = rect.center();
            self.queue.push(Event::PointerMoved(Point {
                x: cx * UNIT,
                y: cy * UNIT,
            }));
        }
        self.frame(env, 0.0);
        self.frame(env, 0.0);
        self.refresh_cells();
        true
    }

    fn previewing(&self) -> bool {
        self.screen.columns && self.screen.page == Page::Categories && self.screen.picker.is_none()
    }

    pub(super) fn nav_list(&self) -> (Id, f32) {
        if self.previewing() {
            (self.screen.category_list_id(), self.screen.category_pitch())
        } else {
            (self.screen.list_id(), self.pitch)
        }
    }

    pub(super) fn focus_cell(&mut self, env: &impl Ambient, row: usize, col: usize) -> bool {
        let Some(c) = self.cells.get(row) else {
            return false;
        };
        let idx = c.page_index;
        let ids = c.ids.clone();
        let id = ids[col.min(ids.len() - 1)];
        let (list, pitch) = self.nav_list();
        self.blurred = false;
        self.ui.focus_row(list, idx, pitch);
        self.frame(env, 0.0);
        for _ in 0..SETTLE_FRAMES {
            self.frame(env, 1.0 / 60.0);
            self.refresh_cells();
            if !self.ui.is_animating() {
                break;
            }
        }
        self.ui.focus_row(list, idx, pitch);
        self.frame(env, 0.0);
        self.ui.set_focus(id);
        self.frame(env, 0.0);
        self.frame(env, 0.0);
        self.refresh_cells();
        true
    }

    pub(super) fn blur(&mut self) {
        if self.blurred {
            return;
        }
        let Some(id) = self.ui.focus() else {
            return;
        };
        self.remembered_focus = Some(id);
        self.blurred = true;
        let (list, pitch) = self.nav_list();
        let at = self
            .locate(id)
            .map(|(r, _)| self.cells[r].page_index)
            .unwrap_or(0);
        self.ui.focus_row(list, at, pitch);
        self.ui.set_focus(Id::new("settings-blurred"));
    }

    pub(super) fn unblur(&mut self, env: &impl Ambient) {
        if !self.blurred {
            return;
        }
        self.restore_focus();
        self.frame(env, 0.0);
        self.refresh_cells();
    }

    pub(super) fn restore_focus(&mut self) {
        if !self.blurred {
            return;
        }
        self.blurred = false;
        if let Some(id) = self.remembered_focus.take() {
            self.ui.set_focus(id);
        }
    }

    pub(super) fn move_focus(&mut self, env: &impl Ambient, row: usize, col: usize) {
        let Some(c) = self.cells.get(row) else {
            return;
        };
        let idx = c.page_index;
        let id = c.ids[col.min(c.ids.len() - 1)];
        self.restore_focus();
        let (list, pitch) = self.nav_list();
        self.ui.focus_row(list, idx, pitch);
        self.frame(env, 0.0);
        for _ in 0..SETTLE_FRAMES {
            if self.ui.responses.get(id).rect.w > 0.0 {
                break;
            }
            self.frame(env, 1.0 / 60.0);
        }
        self.ui.set_focus(id);
        self.frame(env, 0.0);
        self.refresh_cells();
    }

    pub fn category_point(&self, index: usize) -> Option<glass_bench_core::input::Point> {
        let r = self.ui.responses.get(category_id(index)).rect;
        if r.w <= 0.0 || r.h <= 0.0 {
            return None;
        }
        let (cx, cy) = r.center();
        Some(glass_bench_core::input::Point {
            x: self.list_rect.x + cx * UNIT,
            y: self.list_rect.y + cy * UNIT,
        })
    }

    pub fn controls(&self) -> Vec<Control> {
        let mut out = self.ui.controls();
        for c in &mut out {
            c.rect = c.rect.translate(self.list_rect.x, self.list_rect.y);
        }
        out
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &impl Ambient) {
        let lay = env.layout();
        let e = self.appear.value();
        ui::backdrop(
            p,
            lay.full,
            Hue::WashTeal,
            &[
                ui::Glow {
                    rect: Rect::new(-300.0, 300.0, 1400.0, 1000.0),
                    hue: Hue::GlowTealSettings,
                },
                ui::Glow {
                    rect: Rect::new(lay.w - 1100.0, -200.0, 1200.0, 900.0),
                    hue: Hue::GlowTealFaint,
                },
            ],
        );
        ui::clock(p, &st.wall, lay);
        self.publish_hits();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 40.0);
        let (x, y) = origin(env);
        p.push_translate(x, y);
        self.ui.paint(p);
        p.pop_transform();
        p.pop_transform();
        p.pop_alpha();
    }
}
