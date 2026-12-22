use glass_bench_core::geom::Rect;
use glass_bench_core::motion::Tween;
use glass_bench_render::{Painter, TextAlign};
use tv_core::media::MediaItem;

use crate::layout::Layout;
use crate::stage::Stage;
use crate::ui::{self, Backdrop};

pub const SLIDE_SECS: f32 = 12.0;

pub struct Screensaver {
    items: Vec<MediaItem>,
    index: usize,
    since_change: f32,
    pub t: f32,
    pub backdrop: Backdrop,
    fade_in: Tween,
}

impl Screensaver {
    pub fn new(items: Vec<MediaItem>, reduced: bool) -> Screensaver {
        let mut fade_in = Tween::new(0.0);
        fade_in.retarget(
            1.0,
            if reduced { 0.0 } else { 1.2 },
            glass_bench_core::motion::Ease::OutQuad,
        );
        Screensaver {
            items,
            index: 0,
            since_change: 0.0,
            t: 0.0,
            backdrop: Backdrop::default(),
            fade_in,
        }
    }

    pub fn current(&self) -> Option<&MediaItem> {
        self.items.get(self.index)
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn step(&mut self, dt: f32) {
        self.t += dt;
        self.since_change += dt;
        self.fade_in.step(dt);
        self.backdrop.step(dt);
        if self.since_change >= SLIDE_SECS && !self.items.is_empty() {
            self.since_change = 0.0;
            self.index = (self.index + 1) % self.items.len();
        }
    }

    pub fn paint(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        reduced: bool,
        clock: &str,
        lay: &Layout,
    ) {
        let full = Rect::new(0.0, 0.0, lay.w, lay.h);
        let Some(item) = self.items.get(self.index).cloned() else {
            ui::look().wash(p, full, 1.0);
            return;
        };
        self.backdrop.show(st, &item, reduced);
        let drift = ui::drift_for(self.t, reduced);
        self.backdrop.paint(st, p, full, drift);
        let sk = ui::skin();
        glass_bench_ui::dimmed_backdrop(p, &sk, full, 0.55, 0.42);
        glass_bench_ui::fade_to_ink(
            p,
            &sk,
            Rect::new(0.0, lay.h - 440.0, lay.w, 440.0),
            0.85,
            180.0,
        );
        let a = self.fade_in.value();
        p.push_alpha(a);
        let tx = lay.col_x();
        let tw = lay.col_w();
        let line = |size, weight, alpha, width, align| glass_bench_ui::ThemedText {
            size,
            weight,
            alpha,
            width,
            lines: 1,
            align,
        };
        glass_bench_ui::themed_text(
            p,
            &sk,
            (tx, lay.h - 220.0),
            &item.title,
            line(72.0, 700, 1.0, tw, TextAlign::Left),
        );
        glass_bench_ui::themed_text(
            p,
            &sk,
            (tx, lay.h - 130.0),
            &ui::tag_for(&item).unwrap_or_default(),
            line(30.0, 500, 0.7, 900.0, TextAlign::Left),
        );
        glass_bench_ui::themed_text(
            p,
            &sk,
            (lay.right() - 400.0, 90.0),
            clock,
            line(64.0, 500, 0.9, 400.0, TextAlign::Right),
        );
        p.pop_alpha();
    }
}
