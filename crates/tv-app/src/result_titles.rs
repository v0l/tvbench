use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Measurer, Query, Responses, Role, Space, Tree};
use tv_core::geom::Rect;

use crate::measure::SharedMeasure;
use crate::pane::Pane;

const TITLE: Id = Id::new("result-title");
const UNDERLINE: f32 = 3.0;
const SIZE: f32 = 26.0;

#[derive(Default)]
pub struct ResultTitles {
    slots: Vec<Pane>,
}

pub fn span_edges(
    title: &str,
    spans: &[std::ops::Range<usize>],
    weight: u16,
) -> Vec<(f32, f32)> {
    let mut m = SharedMeasure;
    let mut edge = |s: &str| -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        let width = |m: &mut SharedMeasure, t: &str| m.measure(t, SIZE, weight, f32::INFINITY).0;
        if !s.ends_with(' ') {
            return width(&mut m, s);
        }
        let guard = format!("{s}l");
        width(&mut m, &guard) - width(&mut m, "l")
    };
    spans
        .iter()
        .map(|r| (edge(&title[..r.start]), edge(&title[..r.end])))
        .collect()
}

impl ResultTitles {
    pub fn step(&mut self, dt: f32) {
        for s in &mut self.slots {
            s.step(dt);
        }
    }

    pub fn show(
        &mut self,
        slot: usize,
        p: &mut Painter,
        title: &str,
        spans: &[std::ops::Range<usize>],
        rect: Rect,
        focus: f32,
    ) {
        while self.slots.len() <= slot {
            self.slots.push(Pane::new());
        }
        let fc = focus.clamp(0.0, 1.0);
        let bold = fc > 0.5;
        let alpha = 0.62 + 0.38 * fc;
        let y = rect.bottom() + 20.0 + 8.0 * fc;
        let x = rect.x + 2.0;
        let edges = span_edges(title, spans, if bold { 700 } else { 500 });
        let area = Rect::new(x, y, rect.w, 40.0);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().w(rect.w).align(Align::Start).gap(Space::None);
            t.label(title)
                .id(TITLE)
                .role(if bold { Role::Title } else { Role::Button })
                .text_size(SIZE)
                .alpha(alpha)
                .w(rect.w)
                .wrap_lines(1);
            t.end();
        };
        self.slots[slot].run(p, area, false, &mut build);
        for (start, end) in edges {
            let end = end.min(rect.w);
            if start >= rect.w || end <= start {
                continue;
            }
            glass_bench_ui::text_underline(
                p,
                &crate::ui::skin(),
                Rect::new(x + start, y + 32.0, end - start, UNDERLINE),
            );
        }
    }
}
