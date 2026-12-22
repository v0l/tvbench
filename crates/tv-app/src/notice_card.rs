use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Tree};

use crate::page_head::rgb;
use crate::pane::Pane;
use crate::theme::Hue;

const CARD: Id = Id::new("notice-card");
const MAX_W: f32 = 1100.0;
const LINES: usize = 4;

#[derive(Default)]
pub struct NoticeCard {
    pane: Pane,
}

impl NoticeCard {
    pub fn new() -> NoticeCard {
        NoticeCard::default()
    }

    pub fn step(&mut self, dt: f32) {
        self.pane.step(dt);
    }

    pub fn paint(
        &mut self,
        p: &mut Painter,
        at: (f32, f32),
        max_w: f32,
        text: &str,
        focused: bool,
    ) -> Rect {
        let w = max_w.min(MAX_W);
        let area = Rect::new(at.0, at.1, w, 400.0);
        let tint = rgb(Hue::Notice.color());
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().align(Align::Start);
            let card = t
                .list_row(CARD)
                .align_self(Align::Start, Align::Start)
                .gap(Space::Md)
                .pad_xy(Space::Md, Space::Sm);
            if !focused {
                card.passive();
            }
            t.tile("!").tint(tint);
            t.label(text).role(Role::Hint).flex(1.0).wrap_lines(LINES);
            t.end();
            t.end();
        };
        if focused {
            self.pane.ui.set_focus(CARD);
        }
        self.pane.run(p, area, false, &mut build);
        let r = self.pane.ui.responses.get(CARD).rect;
        Rect::new(at.0 + r.x, at.1 + r.y, r.w, r.h)
    }
}
