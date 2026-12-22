use std::sync::Arc;

use glass_bench_core::geom::Rect;
use glass_bench_render::{Gpu, Painter};
use tv_app::busy::Busy;
use tv_app::stage::Stage;

#[test]
fn the_busy_bar_and_panel_draw_a_lit_sweep_inside_their_track() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut busy = Busy::new();
    let mut p = Painter::new(1280.0, 400.0);
    for _ in 0..30 {
        busy.step(1.0 / 60.0);
    }
    busy.bar(&mut p, Rect::new(80.0, 80.0, 560.0, 10.0), false);
    busy.panel(&mut p, Rect::new(80.0, 160.0, 560.0, 160.0), false);
    assert!(p.item_count() > 3);
    if let Ok(dir) = std::env::var("TVBENCH_SHOTS") {
        st.r.render(&p).unwrap();
        let (w, h, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join("busy_bar_and_panel.png");
        glass_bench_render::image_out::write_png(&path, w, h, &rgba).unwrap();
    }
}
