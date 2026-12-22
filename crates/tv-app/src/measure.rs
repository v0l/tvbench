use std::sync::Mutex;

use glass_bench_core::Color;
use glass_bench_render::{FontSet, TextEngine, TextStyle};
use glass_bench_widgets::Measurer;

static ENGINE: Mutex<Option<TextEngine>> = Mutex::new(None);

pub struct SharedMeasure;

impl SharedMeasure {
    pub fn begin_frame() {
        let mut guard = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(engine) = guard.as_mut() {
            engine.begin_frame();
        }
    }
}

impl Measurer for SharedMeasure {
    fn measure(&mut self, text: &str, size: f32, weight: u16, max_w: f32) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let mut guard = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
        let engine =
            guard.get_or_insert_with(|| TextEngine::with_fonts(false, &FontSet::bundled()));
        let mut style = TextStyle::new(size, weight, Color::default());
        style = if max_w.is_finite() {
            style.width(max_w)
        } else {
            style.width(100000.0).lines(1)
        };
        let m = engine.measure(text, &style);
        (m.width, m.height)
    }
}
