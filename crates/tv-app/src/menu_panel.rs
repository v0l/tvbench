use glass_bench_core::geom::{Color, Rect};
use glass_bench_render::Painter;
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, SurfaceStyle, Tree};

use glass_bench_ui::Look;

use crate::overlay_view::MenuItem;
use crate::pane::Pane;
use crate::ui;

const PANEL: Id = Id::new("menu-panel");
const ROW: Id = Id::new("menu-row");
const SIDE: f32 = 20.0;
const MARK_W: f32 = 56.0;
const HEAD_TOP: f32 = 16.0;
pub const HEAD: f32 = 96.0;
pub const TAIL: f32 = 24.0;

#[derive(Default)]
pub struct MenuPanel {
    pane: Pane,
}

pub struct MenuSpec<'a> {
    pub title: &'a str,
    pub items: &'a [MenuItem],
    pub first: usize,
    pub shown: usize,
    pub focus: usize,
    pub rect: Rect,
    pub head: f32,
    pub row_h: f32,
    pub reduced: bool,
    pub accent: Color,
    pub look: Look,
}

impl MenuPanel {
    pub fn step(&mut self, dt: f32) {
        self.pane.step(dt);
    }

    pub fn show(&mut self, p: &mut Painter, s: &MenuSpec) -> Vec<(usize, Rect)> {
        let glass = SurfaceStyle::new(glass_stack(&ui::theme(), 0.78));
        let total = s.items.len();
        let more_above = s.first > 0;
        let more_below = s.first + s.shown < total;
        let row_w = s.rect.w - SIDE * 2.0;
        let head = s.head;
        let row_h = s.row_h;
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .id(PANEL)
                .effects(glass)
                .w(s.rect.w)
                .h(s.rect.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Center);
            t.spacer().h(HEAD_TOP);
            t.row()
                .align(Align::Center)
                .w(row_w)
                .h(head - HEAD_TOP - 8.0);
            t.label(s.title)
                .role(Role::Title)
                .w(row_w * 0.6)
                .wrap_lines(1);
            t.spacer().flex(1.0);
            if more_above {
                t.label("More above").role(Role::Hint).dim().wrap_lines(1);
            }
            t.end();
            for (n, item) in s.items.iter().enumerate().skip(s.first).take(s.shown) {
                let mark_w = if item.selected { MARK_W } else { 0.0 };
                let detail = item.disabled.as_deref().unwrap_or(&item.detail);
                let detail_w = if detail.is_empty() {
                    0.0
                } else {
                    (row_w * 0.34).min(240.0)
                };
                let label_w = row_w - 56.0 - detail_w - mark_w;
                let row = t
                    .list_row(ROW.index(n as u32))
                    .w(row_w)
                    .h(row_h - 8.0)
                    .gap(Space::None)
                    .pad_xy(Space::Md, Space::None);
                if item.disabled.is_some() {
                    row.passive();
                }
                let l = t
                    .label(&item.label)
                    .role(Role::Button)
                    .w(label_w)
                    .wrap_lines(1);
                if item.disabled.is_some() {
                    l.alpha(0.4);
                }
                if detail_w > 0.0 {
                    t.label(detail)
                        .role(Role::Hint)
                        .dim()
                        .w(detail_w)
                        .wrap_lines(1);
                }
                if item.selected {
                    t.label("On").role(Role::Hint).w(mark_w).wrap_lines(1);
                }
                t.end();
                t.spacer().h(8.0);
            }
            if more_below {
                t.row().w(row_w).align(Align::Center);
                t.spacer().flex(1.0);
                t.label("More below").role(Role::Hint).dim().wrap_lines(1);
                t.end();
            }
            t.end();
        };
        if s.focus < total {
            self.pane.ui.set_focus(ROW.index(s.focus as u32));
        }
        s.look.drop_shadow(p, s.rect, 32.0, 50.0, 12.0);
        self.pane.layout_with(s.look, s.rect, s.reduced, &mut build);
        self.pane.draw(p, s.rect);
        let mut out = Vec::new();
        for n in s.first..(s.first + s.shown).min(total) {
            let r = self.pane.ui.responses.get(ROW.index(n as u32)).rect;
            if r.w > 0.0 {
                out.push((n, Rect::new(s.rect.x + r.x, s.rect.y + r.y, r.w, r.h)));
            }
        }
        let _ = s.accent;
        out
    }
}
