use glass_bench_core::geom::Rect;
use glass_bench_core::router::Hits;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Tree};

use crate::pane::Pane;

const ACTION: Id = Id::new("about-action");
const LINE_DP: f32 = 34.0;

#[derive(Default)]
pub struct AboutPanes {
    pane: Pane,
}

impl AboutPanes {
    pub fn new() -> AboutPanes {
        AboutPanes::default()
    }

    pub fn step(&mut self, dt: f32) {
        self.pane.step(dt);
    }

    pub fn code(
        &mut self,
        p: &mut Painter,
        hits: &mut Hits,
        at: Rect,
        caption: &str,
        text: &str,
        action: &str,
    ) {
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().gap(Space::Md).align(Align::Stretch);
            t.label(caption).role(Role::Hint).dim().wrap_lines(2);
            for line in text.lines() {
                t.label(line).role(Role::Title).wrap_lines(3);
            }
            t.list_row(ACTION).h(76.0).pad_xy(Space::Lg, Space::None);
            t.label(action).role(Role::Title).wrap_lines(1);
            t.end();
            t.end();
        };
        self.pane.ui.set_focus(ACTION);
        self.pane.run(p, at, false, &mut build);
        let r = self.pane.ui.responses.get(ACTION).rect;
        if r.w > 0.0 {
            hits.item(Rect::new(at.x + r.x, at.y + r.y, r.w, r.h), None, 0, 0);
        }
    }

    pub fn licences(
        &mut self,
        p: &mut Painter,
        hits: &mut Hits,
        at: Rect,
        lines: &[String],
        top: f32,
        reduced: bool,
    ) -> usize {
        let shown = ((at.h / LINE_DP).floor() as usize).max(2);
        let count = lines.len();
        let offset = hits.follow_rows(top, count, shown, reduced);
        let first = (offset.round().max(0.0) as usize).min(count.saturating_sub(shown));
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .h(at.h)
                .pad_xy(Space::Md, Space::Sm)
                .align(Align::Stretch);
            for line in lines.iter().skip(first).take(shown) {
                t.label(line).role(Role::Hint).h(LINE_DP).wrap_lines(1);
            }
            t.end();
        };
        self.pane.run(p, at, reduced, &mut build);
        let pad = 12.0;
        for n in first..(first + shown).min(count) {
            let y = at.y + pad + (n - first) as f32 * LINE_DP;
            hits.item(Rect::new(at.x, y, at.w, LINE_DP), Some(at), n, 0);
        }
        shown
    }
}
