use std::sync::Arc;

use tv_app::app::App;
use tv_app::scenes::{SIZES, enter, rows_from, scenes, violations};
use tv_app::stage::Stage;
use tv_render::Gpu;

fn settled_boxes(
    app: &mut App,
    st: &mut Stage,
    w: f32,
    h: f32,
) -> Vec<(String, f32, f32, f32, f32)> {
    for _ in 0..6 {
        app.settle(0.5);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
    let p = app.paint(st, w, h);
    st.r.measured_text_boxes(&p)
}

#[test]
fn every_screen_holds_awkward_library_data_at_every_window_size() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    for (w, h) in SIZES {
        for scene in scenes() {
            let mut app = App::stress();
            app.wait_loaded();
            enter(&mut app, &scene).unwrap();
            let boxes = settled_boxes(&mut app, &mut st, w, h);
            let from = rows_from(&scene, &boxes, h);
            for v in violations(&boxes, w, h, from) {
                failures.push(format!("{w}x{h} {}: {v}", scene.name));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
