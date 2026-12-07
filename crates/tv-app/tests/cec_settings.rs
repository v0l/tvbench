use std::sync::Arc;

use tv_app::app::App;
use tv_app::cec_link::CecLink;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_render::Gpu;

fn open_cec_row(app: &mut App) {
    app.open_tab(5);
    app.settle(0.4);
    let rows = app.settings_provider_rows() + 6 + tv_app::subtitle_prefs::ROWS.len();
    for _ in 0..rows + 12 {
        app.press(Key::Down);
        app.settle(0.05);
    }
    app.press(Key::Up);
    app.press(Key::Up);
    app.settle(1.5);
}

fn boxes(st: &mut Stage, app: &mut App, w: f32, h: f32) -> Vec<(String, f32, f32, f32, f32)> {
    for _ in 0..24 {
        app.settle(0.3);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
    let p = app.paint(st, w, h);
    let cut = st.r.truncated_texts(&p);
    let own: Vec<&String> = cut
        .iter()
        .filter(|t| {
            t.contains("cec")
                || t.starts_with("HDMI")
                || t.contains("Make active")
                || t.contains("Send wake")
                || t.contains("Tell the TV")
        })
        .collect();
    assert!(own.is_empty(), "{w}x{h}: truncated CEC text {own:?}");
    st.r.measured_text_boxes(&p)
}

fn fake_service() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("cmd")).unwrap();
    let adapters = [
        tv_core::cec::AdapterState {
            device: "/dev/cec0".into(),
            physical: Some(0x1000),
            logical: Some(4),
            tv_name: Some("LG TV".into()),
            tv_power: Some("on".into()),
            log: vec![],
        },
        tv_core::cec::AdapterState {
            device: "/dev/cec1".into(),
            ..Default::default()
        },
    ];
    std::fs::write(
        dir.path().join("summary"),
        tv_core::cec::settings_lines(&adapters).join("\n"),
    )
    .unwrap();
    dir
}

#[test]
fn the_cec_row_shows_each_adapter_and_both_buttons_write_commands() {
    let dir = fake_service();
    let mut app = App::stress();
    app.env.cec = CecLink::new(Some(dir.path().to_path_buf()));
    app.wait_loaded();
    open_cec_row(&mut app);
    app.settle(1.2);
    assert!(app.env.cec.summary().contains("cec1"));
    app.press(Key::Select);
    app.settle(0.2);
    assert!(dir.path().join("cmd/wake").exists());
    app.press(Key::Down);
    app.settle(0.2);
    app.press(Key::Select);
    app.settle(0.2);
    assert!(dir.path().join("cmd/active").exists());
    assert!(dir.path().join("cmd/dump").exists());
}

#[test]
fn without_the_service_the_row_says_so_and_nothing_is_written() {
    let mut app = App::stress();
    app.env.cec = CecLink::new(None);
    app.wait_loaded();
    assert_eq!(app.env.cec.summary(), "CEC service not running");
    assert!(!app.env.cec.wake());
}

#[test]
fn the_cec_rows_fit_at_both_tv_sizes() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let dir = fake_service();
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0)] {
        let mut st = Stage::with_gpu(gpu.clone()).unwrap();
        let mut app = App::stress();
        app.env.cec = CecLink::new(Some(dir.path().to_path_buf()));
        app.wait_loaded();
        open_cec_row(&mut app);
        app.settle(1.2);
        let b = boxes(&mut st, &mut app, w, h);
        let row = b
            .iter()
            .find(|b| b.0.starts_with("HDMI control"))
            .unwrap_or_else(|| panic!("{w}x{h}: CEC row not painted: {b:?}"));
        assert!(row.2 >= 0.0 && row.2 + row.4 <= h, "{w}x{h}: {row:?}");
        assert!(row.1 >= 0.0 && row.1 + row.3 <= w, "{w}x{h}: {row:?}");
        let hint = b.iter().find(|b| b.0.contains("cec0"));
        assert!(hint.is_some(), "{w}x{h}: adapter line missing");
        if let Some(out) = std::env::var_os("TVBENCH_SHOT_DIR") {
            let p = app.paint(&mut st, w, h);
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(&out).join(format!("settings_cec_{w}x{h}.png"));
            tv_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
    }
}
