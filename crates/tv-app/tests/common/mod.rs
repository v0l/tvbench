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
    a.iter()
        .zip(b)
        .filter(|(x, y)| x.abs_diff(**y) > 2)
        .count()
}

fn tick(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    st.begin_frame(1.0 / 60.0);
    let _ = a.paint(st, w, h);
    a.step(1.0 / 60.0);
}

const CALM_DRIFT_DIVISOR: usize = 5000;

pub fn rested(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    a.wait_loaded();
    let started = std::time::Instant::now();
    let mut calm = 0;
    let mut last = picture(a, st, w, h);
    while calm < 3 && started.elapsed() < std::time::Duration::from_secs(20) {
        for _ in 0..30 {
            tick(a, st, w, h);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        let now = picture(a, st, w, h);
        if drift(&last, &now) < now.len() / CALM_DRIFT_DIVISOR {
            calm += 1;
        } else {
            calm = 0;
        }
        last = now;
    }
}
