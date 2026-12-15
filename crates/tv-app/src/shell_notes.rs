use glass_bench_render::Painter;
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, SurfaceStyle, Tree};
use tv_core::geom::Rect;

use crate::pane::Pane;
use crate::ui;

const NOTE: Id = Id::new("shell-note");

#[derive(Default)]
pub struct ShellNotes {
    chip: Pane,
    banner: Pane,
}

fn note(
    pane: &mut Pane,
    p: &mut Painter,
    at: (f32, f32),
    max_w: f32,
    align: Align,
    text: &str,
    px: f32,
    height: f32,
    dark: f32,
) -> Rect {
    let glass = SurfaceStyle::new(glass_stack(&ui::theme(), dark));
    let area = Rect::new(at.0, at.1, max_w, 80.0);
    let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
        t.col().w(max_w).align(align);
        t.toast(NOTE)
            .effects(glass)
            .max_w(max_w)
            .h(height)
            .pad_xy(Space::Lg, Space::None)
            .gap(Space::None);
        t.label(text)
            .role(Role::Hint)
            .text_size(px)
            .max_w(max_w - 40.0)
            .wrap_lines(1);
        t.end();
        t.end();
    };
    pane.run(p, area, false, &mut build);
    let r = pane.ui.responses.get(NOTE).rect;
    Rect::new(at.0 + r.x, at.1 + r.y, r.w, r.h)
}

impl ShellNotes {
    pub fn step(&mut self, dt: f32) {
        self.chip.step(dt);
        self.banner.step(dt);
    }

    pub fn chip(&mut self, p: &mut Painter, right: f32, text: &str) -> Rect {
        note(
            &mut self.chip,
            p,
            (right - 700.0, 40.0),
            700.0,
            Align::End,
            text,
            18.0,
            26.0,
            0.3,
        )
    }

    pub fn banner(&mut self, p: &mut Painter, max_w: f32, text: &str) -> Rect {
        note(
            &mut self.banner,
            p,
            (96.0, 134.0),
            max_w,
            Align::Start,
            text,
            20.0,
            28.0,
            0.35,
        )
    }
}
