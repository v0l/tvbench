use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;

fn texts(a: &mut App, st: &mut Stage, pref: Pref) -> Vec<String> {
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    a.go_to_settings_row(pref);
    for _ in 0..6 {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, 1920.0, 1080.0);
    }
    a.paint(st, 1920.0, 1080.0).text_runs()
}

fn late(a: &mut App, n: u32) {
    for _ in 0..n {
        a.step(0.03);
        a.note_frame(30.0);
    }
}

#[test]
fn the_render_scale_row_cycles_and_auto_drops_the_scale_only_after_the_levels_are_spent() {
    use tv_app::view_settings::{next_render_scale, render_scale_label};
    let mut s = None;
    let mut seen = Vec::new();
    for _ in 0..4 {
        seen.push(render_scale_label(s));
        s = next_render_scale(s);
    }
    assert_eq!(seen, ["Auto", "100 percent", "75 percent", "50 percent"]);
    assert_eq!(s, None);
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let mut a = App::new();
    a.wait_loaded();
    a.settle(1.0);
    let runs = texts(&mut a, &mut st, Pref::RenderScale);
    assert!(
        runs.iter().any(|t| t.starts_with("Auto: 100 percent")),
        "{runs:?}"
    );
    assert!(
        runs.iter()
            .any(|t| t.contains("Auto lowers the scale only after every quality level")),
        "{runs:?}"
    );
    late(&mut a, 40);
    assert_eq!(a.env.ladder.render_scale, 1.0);
    late(&mut a, 120);
    assert!(a.env.ladder.render_scale < 1.0);
    let runs = texts(&mut a, &mut st, Pref::RenderScale);
    assert!(
        runs.iter().any(|t| t.starts_with("Auto: ")
            && t.contains(" percent. ")
            && !t.starts_with("Auto: 100 percent")),
        "{runs:?}"
    );
}

#[test]
fn the_quality_row_and_system_line_report_the_ladder() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let mut a = App::new();
    a.wait_loaded();
    a.settle(1.0);
    let runs = texts(&mut a, &mut st, Pref::Quality);
    assert!(runs.iter().any(|t| t.starts_with("Auto: High")), "{runs:?}");
    late(&mut a, 40);
    let runs = texts(&mut a, &mut st, Pref::Quality);
    assert!(
        runs.iter()
            .any(|t| t.starts_with("Auto: Medium (stepped down")),
        "{runs:?}"
    );
    let runs = texts(&mut a, &mut st, Pref::System);
    assert!(
        runs.iter()
            .any(|t| t.contains("quality Medium, stepped down 1, up 0, frame budget 16.7 ms")),
        "{runs:?}"
    );
}
