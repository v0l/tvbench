use glass_bench_core::Scale;
use glass_bench_core::nav::NavStack;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Query, Responses, Tree, Ui};
use tv_core::geom::Rect;

use crate::measure::SharedMeasure;
use crate::ui;

pub struct Busy {
    ui: Ui,
    nav: NavStack<u32>,
    dt: f32,
}

impl Default for Busy {
    fn default() -> Self {
        Busy::new()
    }
}

impl Busy {
    pub fn new() -> Busy {
        Busy {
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

    fn frame(
        &mut self,
        p: &mut Painter,
        rect: Rect,
        reduced: bool,
        build: &mut dyn FnMut(&mut Tree, &Responses, &Query),
    ) {
        self.ui.look = ui::look();
        self.ui.reduced = reduced;
        self.ui.scale = Scale {
            factor: 1.0,
            width_dp: rect.w,
            height_dp: rect.h,
        };
        SharedMeasure::begin_frame();
        let dt = std::mem::take(&mut self.dt);
        self.ui
            .frame(&mut self.nav, &[], dt, &mut SharedMeasure, build);
        p.push_translate(rect.x, rect.y);
        self.ui.paint(p);
        p.pop_transform();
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
                .align_self(Align::Center, Align::Center);
            t.busy().w(150.0).h(28.0);
            t.end();
            t.spacer().flex(1.0);
            t.end();
            t.end();
        };
        self.frame(p, rect, reduced, &mut build);
    }

    pub fn bar(&mut self, p: &mut Painter, rect: Rect, reduced: bool) {
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().align(Align::Stretch);
            t.progress_busy().h(rect.h);
            t.end();
        };
        self.frame(p, rect, reduced, &mut build);
    }
}
