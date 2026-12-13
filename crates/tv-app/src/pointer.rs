use glass_bench_core::router::Hits;
use tv_core::focus::{Key, Nav};
use tv_core::geom::Rect;
use tv_core::text_field::{Edit, TextField};

use crate::app::Env;
use crate::view_home::Outcome;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Indicator {
    pub start: f32,
    pub size: f32,
    pub track: Rect,
}

impl Indicator {
    pub fn of(offset: f32, max: f32, view: f32, track: Rect) -> Option<Indicator> {
        if max <= 0.0 {
            return None;
        }
        let total = max + view;
        Some(Indicator {
            start: (offset / total).clamp(0.0, 1.0),
            size: (view / total).clamp(0.05, 1.0),
            track,
        })
    }
}

pub trait Pointable {
    fn hits(&self) -> &Hits;
    fn focus_at(&mut self, row: usize, col: usize, env: &mut Env) -> bool;
    fn nav(&mut self, n: Nav, env: &mut Env) -> bool;
    fn key(&mut self, key: Key, env: &mut Env) -> Outcome;
    fn scroll(
        &mut self,
        _at: (f32, f32),
        _dx: f32,
        _dy: f32,
        _direct: bool,
        _env: &mut Env,
    ) -> bool {
        false
    }
    fn type_ahead(&mut self, _c: char, _env: &mut Env) -> bool {
        false
    }
    fn indicator(&self, _env: &Env) -> Option<Indicator> {
        None
    }
    fn wants_pointer(&self) -> bool {
        true
    }
    fn field(&self) -> Option<&TextField> {
        None
    }
    fn edit(&mut self, _e: Edit, _env: &mut Env) {}
    fn submit(&mut self, _env: &mut Env) -> Outcome {
        Outcome::None
    }
    fn back(&mut self, _env: &mut Env) -> Outcome {
        Outcome::Back
    }
}
