use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, SurfaceStyle, Tree};

use crate::pane::Pane;
use crate::ui;

const NOTE: Id = Id::new("shell-note");

#[derive(Default)]
pub struct ShellNotes {
    chip: Pane,
    banner: Pane,
}

struct Look {
    at: (f32, f32),
    max_w: f32,
    align: Align,
    px: f32,
    height: f32,
    dark: f32,
}

fn note(pane: &mut Pane, p: &mut Painter, look: &Look, text: &str) -> Rect {
    let glass = SurfaceStyle::new(glass_stack(&ui::theme(), look.dark));
    let area = Rect::new(look.at.0, look.at.1, look.max_w, 80.0);
    let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
        t.col().w(look.max_w).align(look.align);
        t.toast(NOTE)
            .effects(glass)
            .max_w(look.max_w)
            .h(look.height)
            .pad_xy(Space::Lg, Space::None)
            .gap(Space::None);
        t.label(text)
            .role(Role::Hint)
            .text_size(look.px)
            .max_w(look.max_w - 40.0)
            .wrap_lines(1);
        t.end();
        t.end();
    };
    pane.run(p, area, false, &mut build);
    let r = pane.ui.responses.get(NOTE).rect;
    Rect::new(look.at.0 + r.x, look.at.1 + r.y, r.w, r.h)
}

impl ShellNotes {
    pub fn step(&mut self, dt: f32) {
        self.chip.step(dt);
        self.banner.step(dt);
    }

    pub fn chip(&mut self, p: &mut Painter, right: f32, text: &str) -> Rect {
        let look = Look {
            at: (right - 700.0, 40.0),
            max_w: 700.0,
            align: Align::End,
            px: 18.0,
            height: 26.0,
            dark: 0.3,
        };
        note(&mut self.chip, p, &look, text)
    }

    pub fn banner(&mut self, p: &mut Painter, max_w: f32, text: &str) -> Rect {
        let look = Look {
            at: (96.0, 134.0),
            max_w,
            align: Align::Start,
            px: 20.0,
            height: 28.0,
            dark: 0.35,
        };
        note(&mut self.banner, p, &look, text)
    }
}
