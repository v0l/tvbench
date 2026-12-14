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
const SKIP: Id = Id::new("skip-button");
const FIT: Id = Id::new("fitted-card");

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

    pub fn skip_button(
        &mut self,
        p: &mut Painter,
        right_top: (f32, f32),
        max_w: f32,
        label: &str,
        focused: bool,
        accent: tv_core::geom::Color,
    ) -> Rect {
        let glass = glass_style(0.7);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().align(Align::Start);
            let b = t
                .button(SKIP, label)
                .h(88.0)
                .effects(glass)
                .align_self(Align::Start, Align::Start);
            if !focused {
                b.passive();
            }
            t.end();
        };
        if focused {
            self.ui.set_focus(SKIP);
        }
        let at = Rect::new(0.0, 0.0, max_w, 140.0);
        self.measure(at, false, &mut build);
        let r = self.ui.responses.get(SKIP).rect;
        let origin = Rect::new(right_top.0 - r.w - r.x, right_top.1 - r.y, max_w, 140.0);
        let rect = Rect::new(right_top.0 - r.w, right_top.1, r.w, r.h);
        if focused {
            p.glow(rect, 44.0, 50.0, accent.alpha(0.55));
        }
        self.run(p, origin, false, &mut build);
        rect
    }

    pub fn fitted_card(
        &mut self,
        p: &mut Painter,
        origin: (f32, f32),
        w: f32,
        lines: &[(&str, Role, usize)],
    ) -> Rect {
        let glass = glass_style(0.72);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().align(Align::Start);
            t.panel()
                .id(FIT)
                .effects(glass)
                .gap(Space::Sm)
                .pad(Space::Lg)
                .w(w)
                .align(Align::Stretch);
            for (text, role, n) in lines {
                let l = t.label(text).role(*role).wrap_lines(*n);
                if *role != Role::Title {
                    l.dim();
                }
            }
            t.end();
            t.end();
        };
        let at = Rect::new(origin.0, origin.1, w, 900.0);
        self.measure(at, false, &mut build);
        let r = self.ui.responses.get(FIT).rect;
        let rect = Rect::new(origin.0 + r.x, origin.1 + r.y, r.w, r.h);
        p.shadow(
            rect,
            36.0,
            60.0,
            crate::theme::Hue::Shadow.color().alpha(0.5),
            0.0,
            14.0,
        );
        self.run(p, at, false, &mut build);
        rect
    }

    pub fn text_card(
        &mut self,
        p: &mut Painter,
        at: Rect,
        lines: &[(&str, Role, usize)],
        shadow: bool,
        ring: Option<tv_core::geom::Color>,
    ) -> Rect {
        let glass = glass_style(0.8);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass)
                .gap(Space::Sm)
                .pad(Space::Lg)
                .align(Align::Stretch);
            for (text, role, n) in lines {
                let l = t.label(text).role(*role).wrap_lines(*n);
                if *role != Role::Title {
                    l.dim();
                }
            }
            t.end();
        };
        if shadow {
            p.shadow(
                at,
                32.0,
                50.0,
                crate::theme::Hue::Shadow.color().alpha(0.5),
                0.0,
                12.0,
            );
        }
        if let Some(c) = ring {
            p.ring(at.inflate(4.0), 36.0, 4.0, c);
        }
        self.run(p, at, false, &mut build);
        at
    }

    pub fn notice(&mut self, p: &mut Painter, at: Rect, title: &str, body: &str) {
        self.text_card(
            p,
            at,
            &[(title, Role::Title, 1), (body, Role::Body, 2)],
            false,
            None,
        );
    }
}

fn glass_style(dark: f32) -> SurfaceStyle {
    SurfaceStyle::new(glass_stack(&ui::theme(), dark))
}
