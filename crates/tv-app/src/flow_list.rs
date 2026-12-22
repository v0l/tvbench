use glass_bench_core::geom::Rect;
use glass_bench_core::router::Hits;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Tree};

use crate::glyphs::icon_badge;
use crate::page_head::rgb;
use crate::pane::Pane;
use crate::theme::Hue;
use crate::ui;

pub const ROW_PITCH: f32 = 104.0;
pub const ROW_H: f32 = 92.0;
const LIST: Id = Id::new("flow-list");
const BADGE: f32 = 64.0;
const PAD: f32 = 12.0;

pub struct FlowRow<'a> {
    pub title: &'a str,
    pub detail: &'a str,
    pub value: &'a str,
    pub error: bool,
    pub icon: Option<&'static str>,
    pub signal: Option<u8>,
    pub selectable: bool,
}

#[derive(Default)]
pub struct FlowList {
    pane: Pane,
}

#[derive(Clone, Copy)]
pub struct FlowState {
    pub scroll: f32,
    pub sel: usize,
    pub reduced: bool,
}

fn row_id(n: usize) -> Id {
    LIST.index(n as u32)
}

fn badge_id(n: usize) -> Id {
    LIST.child("badge").index(n as u32)
}

fn build_row(t: &mut Tree, n: usize, row: &FlowRow) {
    let r = t
        .list_row(row_id(n))
        .h(ROW_H)
        .gap(Space::Md)
        .pad_xy(Space::Lg, Space::None);
    if !row.selectable {
        r.passive().surface_none();
    }
    if row.icon.is_some() {
        t.custom(badge_id(n), BADGE, BADGE);
    }
    t.col().flex(1.0).align(Align::Stretch);
    t.label(row.title).role(Role::Title).wrap_lines(1);
    if !row.detail.is_empty() {
        let d = t.label(row.detail).role(Role::Hint).dim().wrap_lines(1);
        if row.error {
            d.tint(rgb(Hue::Error.color()));
        }
    }
    t.end();
    if !row.value.is_empty() {
        let v = t
            .label(row.value)
            .role(Role::Title)
            .max_w(320.0)
            .wrap_lines(1);
        if row.error && !row.selectable {
            v.tint(rgb(Hue::Error.color()));
        }
    }
    if let Some(sig) = row.signal {
        t.meter(f32::from(sig) / 100.0).w(48.0).h(36.0);
    }
    t.end();
}

impl FlowList {
    pub fn new() -> FlowList {
        FlowList::default()
    }

    pub fn show_following(
        &mut self,
        p: &mut Painter,
        hits: &mut Hits,
        panel: Rect,
        rows: &[FlowRow],
        selected: f32,
        reduced: bool,
    ) {
        let scroll = hits.row_offset();
        let sel = selected.round().max(0.0) as usize;
        let state = FlowState {
            scroll,
            sel,
            reduced,
        };
        self.paint(p, hits, panel, rows, state);
    }

    pub fn step(&mut self, dt: f32) {
        self.pane.step(dt);
    }

    pub fn paint(
        &mut self,
        p: &mut Painter,
        hits: &mut Hits,
        panel: Rect,
        rows: &[FlowRow],
        state: FlowState,
    ) {
        let FlowState {
            scroll,
            sel,
            reduced,
        } = state;
        let shown = ((panel.h - PAD) / ROW_PITCH).round() as usize;
        let first = (scroll.round().max(0.0) as usize).min(rows.len().saturating_sub(shown));
        let last = (first + shown).min(rows.len());
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .pad_xy(Space::Sm, Space::Sm)
                .align(Align::Stretch)
                .h(panel.h);
            for (n, row) in rows.iter().enumerate().skip(first).take(shown) {
                build_row(t, n, row);
                t.spacer().h(ROW_PITCH - ROW_H);
            }
            t.end();
        };
        if rows.get(sel).is_some_and(|r| r.selectable) {
            self.pane.ui.set_focus(row_id(sel));
        }
        self.pane.layout(panel, reduced, &mut build);
        let at = |r: glass_bench_core::Rect| Rect::new(panel.x + r.x, panel.y + r.y, r.w, r.h);
        for (n, row) in rows.iter().enumerate().take(last).skip(first) {
            if !row.selectable {
                continue;
            }
            let r = self.pane.ui.responses.get(row_id(n)).rect;
            if r.w > 0.0 {
                hits.item(at(r), Some(panel), n, 0);
            }
        }
        self.pane.draw(p, panel);
        for (n, row) in rows.iter().enumerate().take(last).skip(first) {
            if let Some(icon) = row.icon {
                let r = self.pane.ui.responses.get(badge_id(n)).rect;
                if r.w > 0.0 {
                    icon_badge(p, at(r), icon);
                }
            }
        }
        glass_bench_ui::paint_list_scroll_bar(
            p,
            &ui::skin(),
            Rect::new(panel.x, panel.y + PAD, panel.w, shown as f32 * ROW_PITCH),
            &glass_bench_ui::ListMetrics::new(rows.len(), ROW_PITCH, 0.0, 0),
            scroll * ROW_PITCH,
            1.0,
        );
    }
}
