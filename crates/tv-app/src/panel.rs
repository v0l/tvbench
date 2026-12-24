use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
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
    pub mark: Option<(f32, f32)>,
}

pub enum PanelOutcome {
    None,
    Close,
    CloseWith(String),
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
    fn scan_code_rect(&self) -> Option<glass_bench_core::geom::Rect> {
        None
    }
    fn selected(&self) -> usize;
    fn keyboard(&self) -> Option<&glass_bench_core::keyboard::Keyboard> {
        None
    }
    fn edit(&mut self, _e: glass_bench_core::text_field::Edit) {}
    fn submit(&mut self) -> PanelOutcome {
        PanelOutcome::None
    }
    fn nav(&mut self, _n: glass_bench_core::focus::Nav) {}
    fn focus_cell(&mut self, row: usize, _col: usize) {
        self.focus_at(row);
    }
    fn field(&self) -> Option<&glass_bench_core::text_field::TextField> {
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
    fn modal(&self) -> bool {
        false
    }
    fn sources_changed(&mut self) -> bool {
        false
    }
    #[cfg(feature = "share")]
    fn found_as(&self) -> Option<sharebench::discovery::Found> {
        None
    }
    fn question(&self) -> Option<String> {
        None
    }
}

pub fn show_backdrop(p: &mut Painter, env: &Env) {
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
