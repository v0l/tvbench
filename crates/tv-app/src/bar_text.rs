use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Tree};

use crate::pane::Pane;

const SIDE_W: f32 = 300.0;
const SIDE_GAP: f32 = 24.0;

#[derive(Default)]
pub struct BarText {
    pane: Pane,
}

impl BarText {
    pub fn step(&mut self, dt: f32) {
        self.pane.step(dt);
    }

    pub fn title(&mut self, p: &mut Painter, rect: Rect, title: &str, side: Option<&str>) {
        let title_w = (rect.w - SIDE_W - SIDE_GAP).max(200.0);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.row().w(rect.w).h(rect.h).align(Align::Start);
            t.label(title)
                .id(Id::new("bar-title"))
                .role(Role::Title)
                .w(title_w)
                .wrap_lines(1);
            t.spacer().flex(1.0);
            if let Some(side) = side {
                t.label(side)
                    .role(Role::Body)
                    .dim()
                    .max_w(SIDE_W)
                    .wrap_lines(1);
            }
            t.end();
        };
        self.pane.run(p, rect, false, &mut build);
    }
}
