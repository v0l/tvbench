use glass_bench_core::Scale;
use glass_bench_core::nav::NavStack;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Tree, Ui};
use tv_core::geom::Rect;

use crate::measure::SharedMeasure;
use crate::page_head::rgb;
use crate::theme::Hue;
use crate::ui;

const CARD: Id = Id::new("notice-card");
const MAX_W: f32 = 1100.0;
const LINES: usize = 4;

pub struct NoticeCard {
    ui: Ui,
    nav: NavStack<u32>,
    dt: f32,
}

impl Default for NoticeCard {
    fn default() -> Self {
        NoticeCard::new()
    }
}

impl NoticeCard {
    pub fn new() -> NoticeCard {
        NoticeCard {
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

    pub fn paint(
        &mut self,
        p: &mut Painter,
        at: (f32, f32),
        max_w: f32,
        text: &str,
        focused: bool,
    ) -> Rect {
        let w = max_w.min(MAX_W);
        self.ui.look = ui::look();
        self.ui.scale = Scale {
            factor: 1.0,
            width_dp: w,
            height_dp: 400.0,
        };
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
            self.ui.set_focus(CARD);
        }
        SharedMeasure::begin_frame();
        let dt = std::mem::take(&mut self.dt);
        self.ui
            .frame(&mut self.nav, &[], dt, &mut SharedMeasure, &mut build);
        let r = self.ui.responses.get(CARD).rect;
        p.push_translate(at.0, at.1);
        self.ui.paint(p);
        p.pop_transform();
        Rect::new(at.0 + r.x, at.1 + r.y, r.w, r.h)
    }
}
