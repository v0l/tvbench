use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_app::ui;

pub fn begin() -> Stage {
    ui::set_pointer_mode(false);
    ui::set_high_contrast(false);
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn picture(a: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<u8> {
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    a.step(1.0 / 60.0);
    st.r.render(&p).unwrap();
    st.r.read_rgba().unwrap().2
}

fn drift(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 2).count()
}

fn tick(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    st.begin_frame(1.0 / 60.0);
    let _ = a.paint(st, w, h);
    a.step(1.0 / 60.0);
}

pub const CALM_DRIFT_BYTES: usize = 64;

pub fn is_calm(drift_bytes: usize, images_in_flight: usize) -> bool {
    images_in_flight == 0 && drift_bytes < CALM_DRIFT_BYTES
}

pub fn sample_frames() -> usize {
    (2.0 / tv_app::text_widget::BLINK_RATE * 60.0).round() as usize
}

pub fn rested(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    let reduced = std::mem::replace(&mut a.env.settings.reduced, true);
    a.wait_loaded();
    let mut calm = 0;
    let mut last = picture(a, st, w, h);
    tv_wait::until("three calm pictures in a row", || {
        for _ in 0..sample_frames() {
            tick(a, st, w, h);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        let now = picture(a, st, w, h);
        if is_calm(drift(&last, &now), st.tex.in_flight()) {
            calm += 1;
        } else {
            calm = 0;
        }
        last = now;
        calm >= 3
    });
    a.env.settings.reduced = reduced;
}
