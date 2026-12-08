use std::sync::Arc;

use tv_app::app::App;
use tv_app::stage::Stage;
use glass_bench_render::{Gpu, Quality};

fn luma(rgba: &[u8]) -> f64 {
    let mut s = 0.0;
    let mut n = 0.0;
    for px in rgba.as_chunks::<4>().0 {
        s += 0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64;
        n += 1.0;
    }
    s / n
}

fn render(app: &mut App, st: &mut Stage) -> f64 {
    let p = app.paint(st, 960.0, 540.0);
    st.r.render(&p).unwrap();
    let (_, _, rgba) = st.r.read_rgba().unwrap();
    luma(&rgba)
}

fn settled_home(gpu: Arc<Gpu>, q: Quality) -> (f64, f64) {
    let mut st = Stage::with_gpu(gpu).unwrap();
    let mut app = App::new();
    app.wait_loaded();
    app.env.settings.quality = Some(q);
    let first = render(&mut app, &mut st);
    let mut last = first;
    for _ in 0..90 {
        app.step(1.0 / 60.0);
        last = render(&mut app, &mut st);
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    (first, last)
}

#[test]
fn high_quality_home_is_not_darker_than_low_and_the_backdrop_fades_in_to_full_strength() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let (low_first, low) = settled_home(gpu.clone(), Quality::Low);
    let (_, high) = settled_home(gpu, Quality::High);
    assert!(
        low > low_first * 1.05,
        "the backdrop texture fades in over the first frames: {low_first} then {low}"
    );
    let ratio = high / low;
    assert!(
        (0.97..=1.03).contains(&ratio),
        "High and Low show the same brightness: low {low}, high {high}"
    );
}
