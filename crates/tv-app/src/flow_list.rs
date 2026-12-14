use glass_bench_core::Scale;
use glass_bench_core::nav::NavStack;
use glass_bench_core::router::Hits;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Tree, Ui};
use tv_core::geom::Rect;

use crate::glyphs::icon_badge;
use crate::measure::SharedMeasure;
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

pub struct FlowList {
    ui: Ui,
    nav: NavStack<u32>,
    dt: f32,
}

impl Default for FlowList {
    fn default() -> Self {
        FlowList::new()
    }
}

fn rgb(c: tv_core::geom::Color) -> u32 {
    let [r, g, b, _] = c.to_rgba8();
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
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
        FlowList {
            ui: Ui::new(
                ui::look(),
                Scale {
                    factor: 1.0,
                    width_dp: 1.0,
                    height_dp: 1.0,
                },
            ),
            nav: NavStack::new(0),
            dt: 0.0,
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.dt += dt;
    }

    pub fn paint(
        &mut self,
        p: &mut Painter,
        hits: &mut Hits,
        panel: Rect,
        rows: &[FlowRow],
        scroll: f32,
        sel: usize,
        reduced: bool,
    ) {
        let shown = ((panel.h - PAD) / ROW_PITCH).round() as usize;
        let first = (scroll.round().max(0.0) as usize).min(rows.len().saturating_sub(shown));
        self.ui.look = ui::look();
        self.ui.reduced = reduced;
        self.ui.scale = Scale {
            factor: 1.0,
            width_dp: panel.w,
            height_dp: panel.h,
        };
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
            self.ui.set_focus(row_id(sel));
        }
        SharedMeasure::begin_frame();
        let dt = std::mem::take(&mut self.dt);
        self.ui
            .frame(&mut self.nav, &[], dt, &mut SharedMeasure, &mut build);
        let at = |r: glass_bench_core::Rect| Rect::new(panel.x + r.x, panel.y + r.y, r.w, r.h);
        for n in first..(first + shown).min(rows.len()) {
            if !rows[n].selectable {
                continue;
            }
            let r = self.ui.responses.get(row_id(n)).rect;
            if r.w > 0.0 {
                hits.item(at(r), Some(panel), n, 0);
            }
        }
        p.push_translate(panel.x, panel.y);
        self.ui.paint(p);
        p.pop_transform();
        for n in first..(first + shown).min(rows.len()) {
            if let Some(icon) = rows[n].icon {
                let r = self.ui.responses.get(badge_id(n)).rect;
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
