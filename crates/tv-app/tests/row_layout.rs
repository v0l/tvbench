use std::sync::Arc;

use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_render::Gpu;

fn overlaps(a: &(String, f32, f32, f32, f32), b: &(String, f32, f32, f32, f32)) -> bool {
    let x = a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
    let y = a.2 < b.2 + b.4 && b.2 < a.2 + a.4;
    x && y
}

#[test]
fn row_titles_never_overlap_the_card_labels_of_the_row_above() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let mut app = App::new();
    app.wait_loaded();
    app.settle(1.0);
    for step in 0..7 {
        for _ in 0..3 {
            st.begin_frame(1.0 / 60.0);
            let _ = app.paint(&mut st, 1920.0, 1080.0);
            app.step(1.0 / 60.0);
        }
        app.settle(1.5);
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(&mut st, 1920.0, 1080.0);
        let nav = ["Search", "Home", "Movies", "Shows", "Library", "Settings"];
        for b in p.text_boxes() {
            if b.2 < 130.0 && !nav.contains(&b.0.as_str()) && !b.0.contains(':') {
                panic!(
                    "after {step} downs {:?} is drawn over the nav bar at y {}",
                    b.0, b.2
                );
            }
        }
        let boxes: Vec<_> = p
            .text_boxes()
            .into_iter()
            .filter(|b| step >= 4 && b.2 > 150.0 && b.2 + b.4 < 1080.0)
            .collect();
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                assert!(
                    !overlaps(a, b),
                    "after {step} downs {:?} at y {} overlaps {:?} at y {}",
                    a.0,
                    a.2,
                    b.0,
                    b.2
                );
            }
        }
        app.press(Key::Down);
    }
}
