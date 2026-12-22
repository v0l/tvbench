use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Query, Responses, Space, Tree};

use crate::pane::Pane;

#[derive(Default)]
pub struct Busy {
    pane: Pane,
}

impl Busy {
    pub fn new() -> Busy {
        Busy::default()
    }

    pub fn step(&mut self, dt: f32) {
        self.pane.step(dt);
    }

    pub fn panel(&mut self, p: &mut Painter, rect: Rect, reduced: bool) {
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.stack().expand();
            t.panel()
                .expand()
                .align_self(Align::Stretch, Align::Stretch);
            t.spacer().flex(1.0);
            t.row()
                .align(Align::Center)
                .align_self(Align::Center, Align::Center)
                .gap(Space::None);
            t.busy().w(150.0).h(28.0);
            t.end();
            t.spacer().flex(1.0);
            t.end();
            t.end();
        };
        self.pane.run(p, rect, reduced, &mut build);
    }

    pub fn bar(&mut self, p: &mut Painter, rect: Rect, reduced: bool) {
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().align(Align::Stretch);
            t.progress_busy().h(rect.h);
            t.end();
        };
        self.pane.run(p, rect, reduced, &mut build);
    }
}
