use glass_bench_core::Scale;
use glass_bench_core::nav::NavStack;
use glass_bench_render::Painter;
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{
    Align, Id, Query, Responses, Role, Space, Surface, SurfaceStyle, Tree, Ui,
};
use tv_core::geom::Rect;

use crate::measure::SharedMeasure;
use crate::ui;

const PILL: Id = Id::new("busy-pill");

pub struct OverlayCards {
    ui: Ui,
    nav: NavStack<u32>,
    dt: f32,
}

impl Default for OverlayCards {
    fn default() -> Self {
        OverlayCards::new()
    }
}

impl OverlayCards {
    pub fn new() -> OverlayCards {
        OverlayCards {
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

    fn measure(
        &mut self,
        at: Rect,
        reduced: bool,
        build: &mut dyn FnMut(&mut Tree, &Responses, &Query),
    ) {
        self.ui.look = ui::look();
        self.ui.reduced = reduced;
        self.ui.scale = Scale {
            factor: 1.0,
            width_dp: at.w,
            height_dp: at.h,
        };
        SharedMeasure::begin_frame();
        self.ui
            .frame(&mut self.nav, &[], 0.0, &mut SharedMeasure, build);
    }

    fn run(
        &mut self,
        p: &mut Painter,
        at: Rect,
        reduced: bool,
        build: &mut dyn FnMut(&mut Tree, &Responses, &Query),
    ) {
        self.ui.look = ui::look();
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
        p.push_translate(at.x, at.y);
        self.ui.paint(p);
        p.pop_transform();
    }

    pub fn busy_pill(
        &mut self,
        p: &mut Painter,
        centre: (f32, f32),
        max_w: f32,
        label: &str,
        reduced: bool,
    ) {
        let glass = glass_style(0.7);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().align(Align::Start);
            t.row()
                .id(PILL)
                .surface(Surface::Overlay)
                .effects(glass)
                .align(Align::Center)
                .gap(Space::Md)
                .pad_xy(Space::Lg, Space::Sm)
                .min_h(84.0);
            t.busy().w(60.0).h(22.0);
            t.label(label).role(Role::Button).wrap_lines(1);
            t.end();
            t.end();
        };
        let at = Rect::new(0.0, 0.0, max_w, 200.0);
        self.measure(at, reduced, &mut build);
        let r = self.ui.responses.get(PILL).rect;
        let origin = Rect::new(
            centre.0 - r.w * 0.5 - r.x,
            centre.1 - r.h * 0.5 - r.y,
            max_w,
            200.0,
        );
        self.run(p, origin, reduced, &mut build);
    }

    pub fn notice(&mut self, p: &mut Painter, at: Rect, title: &str, body: &str) {
        let glass = glass_style(0.8);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass)
                .gap(Space::Sm)
                .pad(Space::Lg)
                .align(Align::Stretch);
            t.label(title).role(Role::Title).wrap_lines(1);
            t.label(body).role(Role::Body).dim().wrap_lines(2);
            t.end();
        };
        self.run(p, at, false, &mut build);
    }
}

fn glass_style(dark: f32) -> SurfaceStyle {
    SurfaceStyle::new(glass_stack(&ui::theme(), dark))
}
