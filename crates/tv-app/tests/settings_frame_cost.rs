use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;

fn cpu_ns() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_nanos() as u64
}

fn median(mut v: Vec<u64>) -> u64 {
    v.sort_unstable();
    v[v.len() / 2]
}

#[test]
fn settings_frame_cost_when_asked() {
    if std::env::var_os("TVBENCH_FRAME_COST").is_none() {
        return;
    }
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    a.go_to_settings_row(Pref::Audio(tv_app::audio_control::Row::Output));
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (390.0, 844.0)] {
        for _ in 0..60 {
            a.step(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
        }
        let mut samples = Vec::new();
        for _ in 0..400 {
            let t = cpu_ns();
            a.step(1.0 / 60.0);
            let p = a.paint(&mut st, w, h);
            samples.push(cpu_ns() - t);
            drop(p);
        }
        let m = median(samples);
        println!(
            "settings frame {w}x{h}: step and paint {:.1} us median wall, {:.2} percent of 16.7 ms",
            m as f64 / 1000.0,
            m as f64 / 16_700_000.0 * 100.0
        );
    }
}
