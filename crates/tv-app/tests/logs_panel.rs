use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::logging;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;

fn config(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-logs-panel-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(logging::log_dir(&d)).unwrap();
    let mut text = String::new();
    for i in 0..260 {
        let level = match i % 13 {
            0 => "WARN",
            5 => "DEBUG",
            _ => "INFO",
        };
        text.push_str(&format!(
            "2026-12-12T18:{:02}:{:02}.{:03}Z {level} tv_app::playback [main] line {i} opened http://jf.lan/Videos/1/stream?api_key=CANARY77\n",
            i / 60,
            i % 60,
            i
        ));
    }
    std::fs::write(logging::log_path(&d), text).unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(d.clone()));
    d
}

fn open_logs(name: &str) -> (App, std::path::PathBuf) {
    let dir = config(name);
    let mut app = App::stress();
    app.wait_loaded();
    app.open_tab(tv_app::nav::Destination::Settings.index());
    app.settle(0.4);
    app.go_to_settings_row(Pref::Logs);
    app.press(Key::Select);
    assert!(app.panel_open());
    (app, dir)
}

fn row_titles(app: &App) -> Vec<String> {
    app.panel_rows().into_iter().map(|r| r.title).collect()
}

#[test]
fn logs_panel_shows_path_level_last_lines_and_copies_the_path() {
    let (mut app, dir) = open_logs("journey");
    let rows = app.panel_rows();
    assert_eq!(rows[0].title, "Log file");
    assert!(
        std::path::Path::new(&rows[0].detail).ends_with("logs/tvbench.log"),
        "{:?}",
        rows[0]
    );
    assert!(rows[0].value.ends_with("KB"), "{:?}", rows[0]);
    assert_eq!(rows[1].value, "Info");

    app.press(Key::Down);
    app.press(Key::Select);
    assert_eq!(app.panel_rows()[1].value, "Debug");
    assert_eq!(logging::saved_level(&dir).as_deref(), Some("debug"));
    app.press(Key::Select);
    app.press(Key::Select);
    assert_eq!(app.panel_rows()[1].value, "Info");

    app.press(Key::Down);
    app.press(Key::Select);
    let rows = app.panel_rows();
    assert_eq!(rows.len(), tv_app::view_logs::SHOWN_LINES);
    assert!(rows.last().unwrap().title.starts_with("line 259 "));
    assert!(rows.iter().all(|r| !r.title.contains("CANARY77")));
    assert!(rows.iter().any(|r| r.bad), "warnings stand out");
    for _ in 0..30 {
        app.press(Key::Up);
    }
    app.settle(0.1);
    app.press(Key::Back);
    assert!(app.panel_open(), "Back leaves the lines first");
    assert_eq!(row_titles(&app)[0], "Log file");

    app.press(Key::Down);
    app.press(Key::Select);
    let copied = app.clipboard_text().unwrap_or_default();
    assert!(
        std::path::Path::new(&copied).ends_with("logs/tvbench.log"),
        "{copied}"
    );
    assert_eq!(app.toast_text(), Some("Path copied"));

    app.press(Key::Back);
    assert!(!app.panel_open());
    tv_app::config::override_config_dir_on_this_thread(None);
}

#[test]
fn logs_panel_fits_desktop_and_phone_and_writes_stills() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [
        (1280.0, 720.0),
        (390.0, 844.0),
        (412.0, 900.0),
        (1920.0, 1080.0),
    ] {
        for lines in [false, true] {
            let (mut app, _dir) = open_logs(&format!("{w}-{lines}"));
            if lines {
                app.press(Key::Down);
                app.press(Key::Down);
                app.press(Key::Select);
            }
            for _ in 0..8 {
                app.settle(0.1);
                st.begin_frame(1.0 / 60.0);
                let _ = app.paint(&mut st, w, h);
            }
            st.begin_frame(1.0 / 60.0);
            let p = app.paint(&mut st, w, h);
            for b in p.text_boxes() {
                assert!(
                    b.1 >= -1.0 && b.1 + b.3 <= w + 1.0,
                    "{w}x{h}: {:?} leaves the screen sideways",
                    b.0
                );
            }
            assert!(
                p.text_boxes().iter().any(|b| b.0 == "Logs"),
                "{w}x{h}: no title"
            );
            if let Ok(dir) = std::env::var("TVBENCH_SHOTS") {
                st.r.render(&p).unwrap();
                let (fw, fh, rgba) = st.r.read_rgba().unwrap();
                let name = if lines { "logs_lines" } else { "logs" };
                let path = std::path::Path::new(&dir).join(format!("{name}_{w}x{h}.png"));
                glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
            }
            tv_app::config::override_config_dir_on_this_thread(None);
        }
    }
}
