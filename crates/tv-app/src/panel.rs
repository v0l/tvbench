use glass_bench_render::{Painter, TextStyle};
use tv_core::focus::Key;
use tv_core::geom::{Color, Rect};
use tv_core::media::MediaId;

use crate::app::Env;
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui::{self, paper, txt};
use glass_bench_core::router::Hits;

pub const ROW_H: f32 = 76.0;
pub const ROW_PITCH: f32 = 88.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelRow {
    pub title: String,
    pub detail: String,
    pub value: String,
    pub dim: bool,
    pub meter: Option<u8>,
    pub bad: bool,
}

pub enum PanelOutcome {
    None,
    Close,
    Reload,
    Play(MediaId),
    Copy(String),
    OpenUrl(String),
}

pub trait Panel {
    fn press(&mut self, key: Key, env: &Env) -> PanelOutcome;
    fn step(&mut self, dt: f32, env: &Env);
    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env);
    fn hits(&self) -> &Hits;
    fn focus_at(&mut self, row: usize);
    fn rows(&self) -> Vec<PanelRow>;
    fn selected(&self) -> usize;
    fn keyboard(&self) -> Option<&tv_core::setup::Keyboard> {
        None
    }
    fn edit(&mut self, _e: tv_core::text_field::Edit) {}
    fn submit(&mut self) -> PanelOutcome {
        PanelOutcome::None
    }
    fn nav(&mut self, _n: tv_core::focus::Nav) {}
    fn focus_cell(&mut self, row: usize, _col: usize) {
        self.focus_at(row);
    }
    fn field(&self) -> Option<&tv_core::text_field::TextField> {
        self.keyboard().map(|k| &k.field)
    }
    fn busy(&self) -> bool {
        false
    }
    fn close_keyboard(&mut self) -> bool {
        false
    }
    fn back(&mut self) -> PanelOutcome {
        PanelOutcome::Close
    }
}

pub fn paint_backdrop(p: &mut Painter, env: &Env) {
    ui::backdrop(
        p,
        env.layout.full,
        Hue::WashBlue,
        &[ui::Glow {
            rect: Rect::new(-200.0, 200.0, 1500.0, 1100.0),
            hue: Hue::GlowBlue,
        }],
    );
}

pub fn paint_header(p: &mut Painter, env: &Env, title: &str, sub: &str, meter: Option<(u8, &str)>) {
    let lay = env.layout;
    let dy = lay.vshift();
    let x = lay.col_x();
    let w = lay.col_w().min(1500.0);
    p.text(
        x,
        130.0 + dy,
        title,
        TextStyle::new(52.0, 700, txt(1.0)).width(w).lines(1),
    );
    p.text(
        x,
        198.0 + dy,
        sub,
        TextStyle::new(28.0, 400, txt(0.7)).width(w).lines(1),
    );
    if let Some((percent, text)) = meter {
        let tw = 460.0_f32.min(w * 0.55);
        self::meter(p, x + w - tw - 70.0, 150.0 + dy, percent, paper(0.9));
        p.text(
            x + w - tw,
            150.0 + dy,
            text,
            TextStyle::new(24.0, 500, txt(0.8)).width(tw).lines(1),
        );
    }
}

pub fn meter(p: &mut Painter, x: f32, y: f32, percent: u8, color: Color) {
    let bars = crate::live::meter_bars(percent);
    for i in 0..4 {
        let h = 12.0 + i as f32 * 8.0;
        let c = if i < bars { color } else { color.alpha(0.2) };
        p.fill(Rect::new(x + i as f32 * 14.0, y + 36.0 - h, 9.0, h), 2.0, c);
    }
}
