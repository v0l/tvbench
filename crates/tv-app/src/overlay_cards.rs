use glass_bench_core::geom::{Color, Rect};
use glass_bench_render::Painter;
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Surface, SurfaceStyle, Tree};

use crate::pane::Pane;
use crate::ui;

type Look = glass_bench_ui::Look;

const PILL: Id = Id::new("busy-pill");
const SKIP: Id = Id::new("skip-button");
const FIT: Id = Id::new("fitted-card");

#[derive(Default)]
pub struct OverlayCards {
    pane: Pane,
}

pub struct SkipButton<'a> {
    pub label: &'a str,
    pub focused: bool,
    pub accent: Color,
}

pub struct CardFrame {
    pub at: Rect,
    pub shadow: bool,
    pub ring: Option<Color>,
}

pub struct CardLine<'a> {
    pub text: &'a str,
    pub role: Role,
    pub lines: usize,
}

impl<'a> CardLine<'a> {
    pub fn new(text: &'a str, role: Role, lines: usize) -> CardLine<'a> {
        CardLine { text, role, lines }
    }
}

fn glass_style(dark: f32) -> SurfaceStyle {
    SurfaceStyle::new(glass_stack(&ui::theme(), dark))
}

fn card_lines(t: &mut Tree, lines: &[CardLine]) {
    for l in lines {
        let label = t.label(l.text).role(l.role).wrap_lines(l.lines);
        if l.role != Role::Title {
            label.dim();
        }
    }
}

impl OverlayCards {
    pub fn new() -> OverlayCards {
        OverlayCards::default()
    }

    pub fn step(&mut self, dt: f32) {
        self.pane.step(dt);
    }

    pub fn busy_pill(
        &mut self,
        p: &mut Painter,
        centre: (f32, f32),
        max_w: f32,
        label: &str,
        reduced: bool,
    ) {
        self.busy_pill_look(p, ui::look(), centre, max_w, label, reduced);
    }

    pub fn busy_pill_look(
        &mut self,
        p: &mut Painter,
        look: Look,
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
        self.pane.layout_with(look, at, reduced, &mut build);
        let r = self.pane.ui.responses.get(PILL).rect;
        let origin = Rect::new(
            centre.0 - r.w * 0.5 - r.x,
            centre.1 - r.h * 0.5 - r.y,
            max_w,
            200.0,
        );
        self.pane.run_with(look, p, origin, reduced, &mut build);
    }

    pub fn skip_button(
        &mut self,
        p: &mut Painter,
        right_top: (f32, f32),
        max_w: f32,
        label: &str,
        focused: bool,
        accent: Color,
    ) -> Rect {
        self.skip_button_look(
            p,
            ui::look(),
            right_top,
            max_w,
            SkipButton {
                label,
                focused,
                accent,
            },
        )
    }

    pub fn skip_button_look(
        &mut self,
        p: &mut Painter,
        look: Look,
        right_top: (f32, f32),
        max_w: f32,
        button: SkipButton,
    ) -> Rect {
        let SkipButton {
            label,
            focused,
            accent,
        } = button;
        let glass = SurfaceStyle {
            rest: glass_style(0.7).rest,
            ..*look.style(Surface::Pill)
        };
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
            self.pane.ui.set_focus(SKIP);
        }
        let at = Rect::new(0.0, 0.0, max_w, 140.0);
        self.pane.layout_with(look, at, false, &mut build);
        let r = self.pane.ui.responses.get(SKIP).rect;
        let origin = Rect::new(right_top.0 - r.w - r.x, right_top.1 - r.y, max_w, 140.0);
        let rect = Rect::new(right_top.0 - r.w, right_top.1, r.w, r.h);
        if focused {
            look.with_accent(accent)
                .glow(p, rect, 44.0, 50.0, glass_bench_ui::Tone::Accent, 0.55);
        }
        self.pane.run_with(look, p, origin, false, &mut build);
        rect
    }

    pub fn fitted_card(
        &mut self,
        p: &mut Painter,
        origin: (f32, f32),
        w: f32,
        lines: &[CardLine],
    ) -> Rect {
        self.fitted_card_look(p, ui::look(), origin, w, lines)
    }

    pub fn fitted_card_look(
        &mut self,
        p: &mut Painter,
        look: Look,
        origin: (f32, f32),
        w: f32,
        lines: &[CardLine],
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
            card_lines(t, lines);
            t.end();
            t.end();
        };
        let at = Rect::new(origin.0, origin.1, w, 900.0);
        self.pane.layout_with(look, at, false, &mut build);
        let r = self.pane.ui.responses.get(FIT).rect;
        let rect = Rect::new(origin.0 + r.x, origin.1 + r.y, r.w, r.h);
        look.drop_shadow(p, rect, 36.0, 60.0, 14.0);
        self.pane.run_with(look, p, at, false, &mut build);
        rect
    }

    pub fn text_card(
        &mut self,
        p: &mut Painter,
        at: Rect,
        lines: &[CardLine],
        shadow: bool,
        ring: Option<Color>,
    ) -> Rect {
        self.text_card_look(p, ui::look(), CardFrame { at, shadow, ring }, lines)
    }

    pub fn text_card_look(
        &mut self,
        p: &mut Painter,
        look: Look,
        frame: CardFrame,
        lines: &[CardLine],
    ) -> Rect {
        let CardFrame { at, shadow, ring } = frame;
        let glass = glass_style(0.8);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass)
                .gap(Space::Sm)
                .pad(Space::Lg)
                .align(Align::Stretch);
            card_lines(t, lines);
            t.end();
        };
        if shadow {
            look.drop_shadow(p, at, 32.0, 50.0, 12.0);
        }
        if let Some(c) = ring {
            look.ring(p, at.inflate(4.0), 36.0, 4.0, c);
        }
        self.pane.run_with(look, p, at, false, &mut build);
        at
    }
}
