use glass_bench_core::Scale;
use glass_bench_core::nav::NavStack;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Tree, Ui};
use tv_core::geom::Rect;

use crate::measure::SharedMeasure;
use crate::theme::Hue;
use crate::ui;

pub const HEAD_H: f32 = 132.0;
pub const NOTE_H: f32 = 34.0;
const STATUS_LINE_H: f32 = 40.0;
const STATUS_PAD: f32 = 28.0;

pub struct Status<'a> {
    pub lines: &'a [(String, bool)],
    pub note: Option<&'a str>,
}

pub fn status_h(lines: usize) -> f32 {
    if lines == 0 {
        0.0
    } else {
        STATUS_PAD + lines as f32 * STATUS_LINE_H
    }
}

pub fn rgb(c: tv_core::geom::Color) -> u32 {
    let [r, g, b, _] = c.to_rgba8();
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

pub fn head(t: &mut Tree, title: &str, sub: &str) {
    head_with(t, title, sub, None);
}

pub fn head_with(t: &mut Tree, title: &str, sub: &str, note: Option<&str>) {
    let h = HEAD_H + if note.is_some() { NOTE_H } else { 0.0 };
    t.col().h(h).gap(Space::Sm).align(Align::Start);
    t.label(title).role(Role::Display).wrap_lines(1);
    t.label(sub).role(Role::Body).dim().wrap_lines(1);
    if let Some(n) = note {
        t.label(n).role(Role::Hint).dim().alpha(0.6).wrap_lines(1);
    }
    t.end();
}

pub fn status(t: &mut Tree, s: &Status) {
    if s.lines.is_empty() {
        return;
    }
    t.panel()
        .h(status_h(s.lines.len()))
        .pad_xy(Space::Lg, Space::Sm)
        .align(Align::Stretch);
    for (line, bad) in s.lines {
        let l = t.label(line).role(Role::Hint).wrap_lines(1);
        if *bad {
            l.tint(rgb(Hue::Error.color()));
        }
    }
    t.end();
}

pub struct PageHead {
    ui: Ui,
    nav: NavStack<u32>,
}

impl Default for PageHead {
    fn default() -> Self {
        PageHead::new()
    }
}

impl PageHead {
    pub fn steps(
        &mut self,
        p: &mut Painter,
        area: Rect,
        brand: &str,
        labels: &str,
        done: usize,
        current: Option<usize>,
    ) {
        self.ui.look = ui::look();
        self.ui.scale = Scale {
            factor: 1.0,
            width_dp: area.w,
            height_dp: area.h,
        };
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.row().align(Align::Center).h(area.h);
            t.label(brand).role(Role::Title).flex(1.0);
            t.stepper(Id::new("setup-steps"), labels, done, current);
            t.end();
        };
        SharedMeasure::begin_frame();
        self.ui
            .frame(&mut self.nav, &[], 0.0, &mut SharedMeasure, &mut build);
        p.push_translate(area.x, area.y);
        self.ui.paint(p);
        p.pop_transform();
    }
    pub fn new() -> PageHead {
        PageHead {
            ui: Ui::new(
                ui::look(),
                Scale {
                    factor: 1.0,
                    width_dp: 1.0,
                    height_dp: 1.0,
                },
            ),
            nav: NavStack::new(0),
        }
    }

    pub fn paint(&mut self, p: &mut Painter, at: Rect, title: &str, sub: &str, s: &Status) -> f32 {
        let gap = if s.lines.is_empty() { 0.0 } else { 16.0 };
        let note_h = if s.note.is_some() { NOTE_H } else { 0.0 };
        let h = HEAD_H + note_h + status_h(s.lines.len()) + gap;
        self.ui.look = ui::look();
        self.ui.scale = Scale {
            factor: 1.0,
            width_dp: at.w,
            height_dp: h,
        };
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().align(Align::Stretch);
            head_with(t, title, sub, s.note);
            status(t, s);
            t.end();
        };
        SharedMeasure::begin_frame();
        self.ui
            .frame(&mut self.nav, &[], 0.0, &mut SharedMeasure, &mut build);
        p.push_translate(at.x, at.y);
        self.ui.paint(p);
        p.pop_transform();
        at.y + h
    }
}
