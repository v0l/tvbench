use std::sync::Arc;

use tv_app::app::App;
use tv_app::scenes::{SIZES, enter, rect_violations, rows_from, scenes, violations};
use tv_app::stage::Stage;
use tv_core::geom::Rect;
use tv_render::Gpu;

type Boxes = Vec<(String, f32, f32, f32, f32)>;

fn settled(app: &mut App, st: &mut Stage, w: f32, h: f32) -> (Boxes, Vec<Rect>) {
    for _ in 0..6 {
        app.settle(0.5);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
    let p = app.paint(st, w, h);
    (st.r.measured_text_boxes(&p), p.panel_rects())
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
            let (boxes, rects) = settled(&mut app, &mut st, w, h);
            let from = rows_from(&scene, &boxes, h);
            for v in violations(&boxes, w, h, from) {
                failures.push(format!("{w}x{h} {}: {v}", scene.name));
            }
            let rect_from = if scene.region_clipped {
                h * if scene.name == "home_apps" { 0.0 } else { 0.2 }
            } else {
                from
            };
            let rects: Vec<Rect> = rects.into_iter().filter(|r| r.w > 14.0).collect();
            for v in rect_violations(&boxes, &rects, w, h, rect_from) {
                failures.push(format!("{w}x{h} {}: {v}", scene.name));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_button_over_text_is_reported() {
    let boxes = vec![("Play".to_string(), 100.0, 100.0, 80.0, 30.0)];
    let covering = vec![Rect::new(120.0, 95.0, 160.0, 60.0)];
    assert!(!rect_violations(&boxes, &covering, 1920.0, 1080.0, 1080.0).is_empty());
    let containing = vec![Rect::new(90.0, 90.0, 120.0, 50.0)];
    assert!(rect_violations(&boxes, &containing, 1920.0, 1080.0, 1080.0).is_empty());
}
