use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Role, Space, SurfaceStyle, Tree};
use glass_bench_widgets::{Query, Responses};

use crate::pane::Pane;
use crate::theme::Hue;
use crate::ui;

const TITLE: Id = Id::new("setup-title");

#[derive(Default)]
pub struct SetupCards {
    title: Pane,
    code: Pane,
}

pub struct TitleSpec<'a> {
    pub title: &'a str,
    pub sub: &'a str,
    pub width: f32,
    pub sub_width: f32,
}

impl SetupCards {
    pub fn step(&mut self, dt: f32) {
        self.title.step(dt);
        self.code.step(dt);
    }

    pub fn title(&mut self, p: &mut Painter, at: (f32, f32), s: &TitleSpec, max_h: f32) -> f32 {
        let area = Rect::new(at.0, at.1, s.width, max_h);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().w(s.width).align(Align::Start).gap(Space::None);
            t.label(s.title)
                .role(Role::Display)
                .text_size(60.0)
                .w(s.width)
                .wrap_lines(3);
            t.spacer().flex(0.0).h(28.0);
            t.label(s.sub)
                .id(TITLE)
                .role(Role::Body)
                .text_size(30.0)
                .dim()
                .w(s.sub_width)
                .wrap_lines(5);
            t.end();
        };
        self.title.run(p, area, false, &mut build);
        let sub = self.title.ui.responses.get(TITLE).rect;
        at.1 + sub.y + sub.h
    }

    pub fn done(&mut self, p: &mut Painter, ring: Rect) {
        let green = Hue::Success.color();
        let look = ui::look().with_accent(green);
        let radius = ring.w * 0.5;
        look.glow(p, ring, radius, 60.0, glass_bench_ui::Tone::Accent, 0.35);
        look.fill(p, ring, radius, glass_bench_ui::Tone::Accent, 1.0);
        glass_bench_ui::icon(p, ring, glass_bench_ui::Icon::Check, "", 700, ui::ink());
    }

    pub fn code(&mut self, p: &mut Painter, panel: Rect, text: &str) {
        let glass = SurfaceStyle::new(glass_stack(&ui::theme(), 0.3));
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass)
                .w(panel.w)
                .h(panel.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Center);
            t.spacer().flex(1.0);
            t.label(text)
                .role(Role::Display)
                .text_size(96.0)
                .max_w(panel.w)
                .wrap_lines(1);
            t.spacer().flex(1.0);
            t.end();
        };
        self.code.run(p, panel, false, &mut build);
    }
}
