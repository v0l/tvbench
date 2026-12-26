use glass_bench_core::Scale;
use glass_bench_core::geom::Rect;
use glass_bench_core::nav::NavStack;
use glass_bench_render::Painter;
use glass_bench_widgets::{Query, Responses, Tree, Ui};

use crate::measure::SharedMeasure;
use crate::ui;

pub struct Pane {
    pub ui: Box<Ui>,
    nav: NavStack<u32>,
    dt: f32,
}

impl Default for Pane {
    fn default() -> Self {
        Pane::new()
    }
}

impl Pane {
    pub fn new() -> Pane {
        Pane {
            ui: Box::new(Ui::new(
                ui::look(),
                Scale {
                    factor: 1.0,
                    width_dp: 1.0,
                    height_dp: 1.0,
                },
            )),
            nav: NavStack::new(0),
            dt: 0.0,
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.dt += dt;
    }

    pub fn layout(
        &mut self,
        at: Rect,
        reduced: bool,
        build: &mut dyn FnMut(&mut Tree, &Responses, &Query),
    ) {
        self.layout_with(ui::look(), at, reduced, build);
    }

    pub fn layout_with(
        &mut self,
        look: glass_bench_ui::Look,
        at: Rect,
        reduced: bool,
        build: &mut dyn FnMut(&mut Tree, &Responses, &Query),
    ) {
        self.ui.look = look;
        self.ui.reduced = reduced;
        self.ui.scale = Scale {
            factor: 1.0,
            width_dp: at.w,
            height_dp: at.h,
        };
        SharedMeasure::begin_frame();
        let dt = std::mem::take(&mut self.dt);
        self.ui
            .frame(&mut self.nav, &[], dt, &mut SharedMeasure, build);
    }

    pub fn draw(&mut self, p: &mut Painter, at: Rect) {
        p.push_translate(at.x, at.y);
        self.ui.paint(p);
        p.pop_transform();
    }

    pub fn run(
        &mut self,
        p: &mut Painter,
        at: Rect,
        reduced: bool,
        build: &mut dyn FnMut(&mut Tree, &Responses, &Query),
    ) {
        self.layout(at, reduced, build);
        self.draw(p, at);
    }

    pub fn run_with(
        &mut self,
        look: glass_bench_ui::Look,
        p: &mut Painter,
        at: Rect,
        reduced: bool,
        build: &mut dyn FnMut(&mut Tree, &Responses, &Query),
    ) {
        self.layout_with(look, at, reduced, build);
        self.draw(p, at);
    }
}
