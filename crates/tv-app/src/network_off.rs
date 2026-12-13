use glass_bench_render::Painter;
use tv_core::focus::{Key, Nav};
use tv_core::setup::Keyboard;
use tv_core::text_field::{Edit, TextField};

use crate::app::Env;
use glass_bench_core::router::Hits;
use crate::stage::Stage;

pub enum NetworkView {}

impl NetworkView {
    pub fn finished(&self) -> bool {
        match *self {}
    }

    pub fn hits(&self) -> &Hits {
        match *self {}
    }

    pub fn in_text_entry(&self) -> bool {
        match *self {}
    }

    pub fn field(&self) -> Option<&TextField> {
        match *self {}
    }

    pub fn keyboard(&self) -> Option<&Keyboard> {
        match *self {}
    }

    pub fn selected(&self) -> usize {
        match *self {}
    }

    pub fn press(&mut self, _key: Key, _env: &Env) {
        match *self {}
    }

    pub fn close_keyboard(&mut self) -> bool {
        match *self {}
    }

    pub fn back(&mut self) {
        match *self {}
    }

    pub fn nav(&mut self, _n: Nav) {
        match *self {}
    }

    pub fn focus_at(&mut self, _row: usize, _col: usize) -> bool {
        match *self {}
    }

    pub fn type_char(&mut self, _c: char) {
        match *self {}
    }

    pub fn backspace(&mut self) {
        match *self {}
    }

    pub fn edit(&mut self, _ed: Edit) {
        match *self {}
    }

    pub fn submit(&mut self) {
        match *self {}
    }

    pub fn step(&mut self, _dt: f32, _env: &Env, _state: &tv_core::network::NetworkState) {
        match *self {}
    }

    pub fn paint(&mut self, _st: &mut Stage, _p: &mut Painter, _env: &Env) {
        match *self {}
    }
}
