use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;

const SIZES: [(f32, f32); 8] = [
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
    (5120.0, 1440.0),
    (1080.0, 1920.0),
    (1280.0, 800.0),
];

const PI5: &str = include_str!("data/pi5_hdmi_state_2560x1440.txt");

fn check_row(st: &mut Stage, state: &str, label: &str, w: f32, h: f32) {
    let dir = std::env::temp_dir().join(format!("tvb-hdmi-layout-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hdmi-state");
    std::fs::write(&path, state).unwrap();
    tv_app::hdmi_link::set_state_path(Some(path));
    let mut app = App::stress();
    app.wait_loaded();
    app.open_tab(tv_app::nav::Destination::Settings.index());
    app.settle(0.4);
    app.go_to_settings_row(Pref::Display);
    for _ in 0..24 {
        app.settle(0.3);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
    let p = app.paint(st, w, h);
    let cut = st.r.truncated_texts(&p);
    let own: Vec<&String> = cut
        .iter()
        .filter(|t| t.contains(label) || t.contains("Display link"))
        .collect();
    assert!(own.is_empty(), "{w}x{h}: truncated {own:?}");
    let boxes = st.r.measured_text_boxes(&p);
    let value = boxes
        .iter()
        .find(|b| b.0.contains(label))
        .unwrap_or_else(|| panic!("{w}x{h}: {label:?} not painted: {boxes:?}"));
    assert!(
        value.1 >= 0.0 && value.1 + value.3 <= w,
        "{w}x{h}: {value:?}"
    );
    assert!(
        value.2 >= 0.0 && value.2 + value.4 <= h,
        "{w}x{h}: {value:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_display_link_row_fits_at_every_window_shape() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let no_signal = PI5.replace("crtc=crtc-2", "crtc=(null)");
    for (w, h) in SIZES {
        check_row(&mut st, PI5, "2560x1440 60 Hz 8 bit RGB", w, h);
        check_row(&mut st, &no_signal, "no signal", w, h);
        check_row(
            &mut st,
            "no HDMI state readable\n",
            "unknown (debugfs not readable)",
            w,
            h,
        );
    }
}
