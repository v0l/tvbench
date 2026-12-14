use glass_bench_render::Painter;
use tv_core::focus::Key;
use tv_core::geom::{Color, Rect};
use tv_core::media::MediaId;

use crate::app::Env;
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui;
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

pub fn meter(p: &mut Painter, x: f32, y: f32, percent: u8, color: Color) {
    let bars = crate::live::meter_bars(percent);
    for i in 0..4 {
        let h = 12.0 + i as f32 * 8.0;
        let c = if i < bars { color } else { color.alpha(0.2) };
        p.fill(Rect::new(x + i as f32 * 14.0, y + 36.0 - h, 9.0, h), 2.0, c);
    }
}
