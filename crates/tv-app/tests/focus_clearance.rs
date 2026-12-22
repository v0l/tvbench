use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;

const HINT_BAR_TOP_FROM_BOTTOM: f32 = 92.0;

fn hint_bar_top(h: f32, scale: f32) -> f32 {
    if h / scale > 1400.0 {
        h
    } else {
        h - HINT_BAR_TOP_FROM_BOTTOM * scale
    }
}

fn frames(app: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
        app.step(1.0 / 60.0);
    }
}

fn focused_text_bottom(
    app: &App,
    boxes: &[(String, f32, f32, f32, f32)],
    lay: &tv_app::layout::Layout,
) -> Option<f32> {
    let (row, col) = app.focused()?;
    let r = app.slot_rect(row, col)?;
    let (x0, x1) = (r.x * lay.scale, r.right() * lay.scale);
    let top = r.bottom() * lay.scale;
    boxes
        .iter()
        .filter(|b| b.1 + b.3 > x0 && b.1 < x1 && b.2 >= top - 4.0 && b.2 < top + 70.0 * lay.scale)
        .map(|b| b.2 + b.4)
        .fold(None, |m: Option<f32>, v| Some(m.map_or(v, |m| m.max(v))))
        .or(Some(top))
}

#[test]
fn the_focused_home_row_and_its_label_stay_above_the_key_hints_bar() {
    for (w, h) in tv_app::scenes::SIZES {
        let gpu = Arc::new(Gpu::headless().unwrap());
        let mut st = Stage::with_gpu(gpu).unwrap();
        let mut app = App::new();
        app.wait_loaded();
        app.settle(1.0);
        let lay = tv_app::layout::Layout::new(w, h, 0);
        for step in 0..9 {
            frames(&mut app, &mut st, w, h, 90);
            let p = app.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            let (row, _) = app.focused().unwrap();
            if row >= 3 {
                let bottom = focused_text_bottom(&app, &boxes, &lay).unwrap();
                let limit = hint_bar_top(h, lay.scale);
                assert!(
                    bottom <= limit + 1.0,
                    "{w}x{h} down {step} row {row}: focused row text ends at {bottom:.0}, hint bar starts at {limit:.0}"
                );
            }
            app.press(Key::Down);
        }
    }
}

#[test]
fn the_focused_settings_row_stays_above_the_key_hints_bar_and_inside_the_window() {
    for (w, h) in tv_app::scenes::SIZES {
        let gpu = Arc::new(Gpu::headless().unwrap());
        let mut st = Stage::with_gpu(gpu).unwrap();
        let mut app = App::new();
        app.wait_loaded();
        app.settle(1.0);
        app.open_tab(tv_app::nav::Destination::Settings.index());
        app.settle(0.5);
        let lay = tv_app::layout::Layout::new(w, h, 0);
        let last = app.settings_row_of(Pref::KeyHints).unwrap();
        for _ in 0..last + 2 {
            frames(&mut app, &mut st, w, h, 60);
            if let Some((row, col)) = app.focused()
                && let Some(r) = app.slot_rect(row, col)
            {
                let bottom = r.bottom() * lay.scale;
                let limit = hint_bar_top(h, lay.scale);
                assert!(
                    bottom <= limit + 1.0,
                    "{w}x{h} settings row {row}: row ends at {bottom:.0}, hint bar starts at {limit:.0}"
                );
            }
            app.press(Key::Down);
        }
    }
}
