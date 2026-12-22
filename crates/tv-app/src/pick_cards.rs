use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Surface, SurfaceStyle, Tree};

use crate::pane::Pane;
use crate::ui;

const CARD: Id = Id::new("pick-card");
const BADGE: Id = Id::new("pick-badge");

pub struct PickCard<'a> {
    pub title: &'a str,
    pub sub: &'a str,
    pub note: &'a str,
    pub connect: bool,
    pub focused: bool,
}

#[derive(Default)]
pub struct PickCards {
    cards: Vec<Pane>,
}

pub struct Placed {
    pub card: Rect,
    pub badge: Rect,
}

impl PickCards {
    pub fn step(&mut self, dt: f32) {
        for c in &mut self.cards {
            c.step(dt);
        }
    }

    pub fn show(
        &mut self,
        slot: usize,
        p: &mut Painter,
        rect: Rect,
        c: &PickCard,
        reduced: bool,
    ) -> Placed {
        while self.cards.len() <= slot {
            self.cards.push(Pane::new());
        }
        let pane = &mut self.cards[slot];
        let glass = SurfaceStyle::new(glass_stack(&ui::theme(), 0.25));
        let text_w = rect.w - 24.0 - 72.0 - 20.0 - 24.0;
        let note_w = if c.connect {
            rect.w - 48.0 - 170.0
        } else {
            rect.w - 48.0
        };
        pane.ui.set_pointer_override(Some(ui::pointer_mode()));
        if c.focused {
            pane.ui.set_focus(CARD);
        }
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            let card = t
                .list_row(CARD)
                .w(rect.w)
                .h(rect.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Start);
            if c.focused {
                card.surface(Surface::Row);
            } else {
                card.passive().effects(glass);
            }
            t.col()
                .w(rect.w)
                .h(rect.h)
                .align(Align::Start)
                .gap(Space::None);
            t.spacer().flex(0.0).h(22.0);
            t.row()
                .w(rect.w)
                .h(80.0)
                .align(Align::Start)
                .gap(Space::None);
            t.spacer().flex(0.0).w(24.0);
            t.spacer().id(BADGE).flex(0.0).w(72.0).h(72.0);
            t.spacer().flex(0.0).w(20.0);
            t.col().w(text_w).align(Align::Start).gap(Space::None);
            t.label(c.title)
                .role(Role::Title)
                .text_size(32.0)
                .w(text_w)
                .wrap_lines(1);
            if !c.sub.is_empty() {
                t.label(c.sub)
                    .role(Role::Hint)
                    .text_size(24.0)
                    .dim()
                    .w(text_w)
                    .wrap_lines(1);
            }
            t.end();
            t.end();
            t.spacer().flex(1.0);
            t.row()
                .w(rect.w)
                .h(50.0)
                .align(Align::Center)
                .gap(Space::None);
            t.spacer().flex(0.0).w(24.0);
            t.label(c.note)
                .role(Role::Hint)
                .text_size(24.0)
                .dim()
                .w(note_w)
                .wrap_lines(if c.connect { 1 } else { 2 });
            if c.connect {
                t.spacer().flex(1.0);
                t.badge("Connect")
                    .role(Role::Button)
                    .text_size(26.0)
                    .w(150.0)
                    .h(48.0);
                t.spacer().flex(0.0).w(24.0);
            }
            t.end();
            t.spacer().flex(0.0).h(24.0);
            t.end();
            t.end();
        };
        pane.run(p, rect, reduced, &mut build);
        let b = pane.ui.responses.get(BADGE).rect;
        Placed {
            card: rect,
            badge: Rect::new(rect.x + b.x, rect.y + b.y, b.w, b.h),
        }
    }
}
