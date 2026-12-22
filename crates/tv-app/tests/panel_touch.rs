use std::sync::Arc;

use glass_bench_core::input::{Event, Point, TouchPhase};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::media::{FrontendRow, SignalReading};

fn frames(a: &mut App, st: &mut Stage, n: usize) {
    for _ in 0..n {
        a.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, 1920.0, 1080.0);
        a.step(1.0 / 60.0);
    }
}

fn row(i: u32) -> FrontendRow {
    FrontendRow {
        index: i,
        name: format!("Tuner {i}"),
        kind: "DVB-S2".into(),
        in_use: false,
        freq_mhz: 10847,
        reading: SignalReading {
            locked: true,
            strength: 60,
            quality: 70,
        },
    }
}

fn touch(a: &mut App, id: u64, phase: TouchPhase, at: Point) {
    a.input(Event::Touch { id, phase, at });
}

fn tuner_app() -> (App, Stage) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tuner_with(vec![("Box".into(), (0..16).map(row).collect())]);
    frames(&mut a, &mut st, 10);
    (a, st)
}

#[test]
fn a_finger_drag_scrolls_a_panel_list() {
    let (mut a, _st) = tuner_app();
    let before = a.flow_row_offset();
    touch(&mut a, 1, TouchPhase::Started, Point { x: 900.0, y: 900.0 });
    for step in 1..=12 {
        touch(
            &mut a,
            1,
            TouchPhase::Moved,
            Point {
                x: 900.0,
                y: 900.0 - 40.0 * step as f32,
            },
        );
    }
    touch(&mut a, 1, TouchPhase::Ended, Point { x: 900.0, y: 420.0 });
    assert!(a.flow_row_offset() > before, "stayed at {before}");
}

#[test]
fn a_touch_tap_on_a_panel_row_acts_like_ok() {
    let (mut a, mut st) = tuner_app();
    frames(&mut a, &mut st, 5);
    assert!(a.panel_open());
    let at = a.slot_center(3, 0).expect("row 3 on screen");
    touch(&mut a, 1, TouchPhase::Started, at);
    touch(&mut a, 1, TouchPhase::Ended, at);
    assert!(!a.panel_open());
}
