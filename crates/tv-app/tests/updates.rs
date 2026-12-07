use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use tv_app::app::App;
use tv_app::scenes::{SIZES, enter, rect_violations, rows_from, scenes, violations};
use tv_app::stage::Stage;
use tv_app::updates::{FirstFrame, Status, UpdateCheck, check, evaluate, url_from_config};
use tv_core::geom::Rect;
use tv_render::Gpu;

struct Fake {
    url: String,
    hits: Arc<AtomicUsize>,
}

fn fake_server(status: &'static str, body: &'static str) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/latest.json", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            counter.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    Fake { url, hits }
}

fn wait_done(u: &mut UpdateCheck) {
    let t = Instant::now();
    while matches!(u.status, Status::Checking) && t.elapsed() < Duration::from_secs(10) {
        u.poll();
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn with_no_url_nothing_is_requested_and_the_row_says_off() {
    let mut u = UpdateCheck::new(None);
    assert_eq!(u.status, Status::Off);
    assert!(!u.start());
    assert_eq!(u.status, Status::Off);
    assert_eq!(u.value_label(), "Off");
    assert!(u.url().is_none());
}

#[test]
fn the_config_file_url_is_read_and_only_http_urls_count() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(url_from_config(dir.path()), None);
    std::fs::write(
        dir.path().join("update.toml"),
        "url = \"https://example.org/x.json\"\n",
    )
    .unwrap();
    assert_eq!(
        url_from_config(dir.path()).as_deref(),
        Some("https://example.org/x.json")
    );
    std::fs::write(
        dir.path().join("update.toml"),
        "url = \"file:///etc/passwd\"\n",
    )
    .unwrap();
    assert_eq!(url_from_config(dir.path()), None);
    std::fs::write(dir.path().join("update.toml"), "not toml [[[").unwrap();
    assert_eq!(url_from_config(dir.path()), None);
    std::fs::write(dir.path().join("update.toml"), "url = \"\"\n").unwrap();
    assert_eq!(url_from_config(dir.path()), None);
}

#[test]
fn evaluate_compares_the_offered_version_with_the_running_one() {
    assert_eq!(
        evaluate("0.1.0", br#"{"version":"0.2.0"}"#),
        Status::Available("0.2.0".into())
    );
    assert_eq!(
        evaluate("0.2.0", br#"{"version":"0.2.0"}"#),
        Status::UpToDate
    );
    assert_eq!(
        evaluate("0.3.0", br#"{"version":"0.2.0","bundle":"x"}"#),
        Status::UpToDate
    );
    assert!(matches!(evaluate("0.1.0", b"<html>"), Status::Failed(_)));
    assert!(matches!(
        evaluate("0.1.0", br#"{"version":"soon"}"#),
        Status::Failed(_)
    ));
}

#[test]
fn check_reports_a_fetch_error_in_one_short_line() {
    let long = "x".repeat(300);
    let s = check("http://x", "0.1.0", &|_| Err(long.clone()));
    match s {
        Status::Failed(m) => assert!(m.chars().count() <= 60, "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_newer_version_on_the_fake_server_is_offered() {
    let server = fake_server("200 OK", r#"{"version":"99.0.0"}"#);
    let mut u = UpdateCheck::new(Some(server.url.clone()));
    assert!(u.start());
    assert_eq!(u.status, Status::Checking);
    assert!(!u.start());
    wait_done(&mut u);
    assert_eq!(u.status, Status::Available("99.0.0".into()));
    assert_eq!(u.value_label(), "Available");
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);
}

#[test]
fn the_running_version_on_the_fake_server_is_up_to_date() {
    let body: &'static str = Box::leak(
        format!(r#"{{"version":"{}"}}"#, tv_app::updates::CURRENT_VERSION).into_boxed_str(),
    );
    let server = fake_server("200 OK", body);
    let mut u = UpdateCheck::new(Some(server.url.clone()));
    u.start();
    wait_done(&mut u);
    assert_eq!(u.status, Status::UpToDate);
}

#[test]
fn a_server_error_and_a_dead_address_both_end_as_failed() {
    let server = fake_server("500 Internal Server Error", "boom");
    let mut u = UpdateCheck::new(Some(server.url.clone()));
    u.start();
    wait_done(&mut u);
    assert!(matches!(u.status, Status::Failed(_)), "{:?}", u.status);

    let dead = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/latest.json", l.local_addr().unwrap())
    };
    let mut u = UpdateCheck::new(Some(dead));
    u.start();
    wait_done(&mut u);
    assert!(matches!(u.status, Status::Failed(_)), "{:?}", u.status);
}

#[test]
fn building_the_app_and_stepping_makes_no_request() {
    let server = fake_server("200 OK", r#"{"version":"99.0.0"}"#);
    let mut app = App::stress();
    app.env.updates = UpdateCheck::new(Some(server.url.clone()));
    app.wait_loaded();
    app.settle(1.0);
    assert_eq!(server.hits.load(Ordering::SeqCst), 0);
    assert_eq!(app.env.updates.status, Status::Idle);
}

#[test]
fn pressing_ok_on_the_updates_row_checks_once_and_shows_the_answer() {
    let server = fake_server("200 OK", r#"{"version":"99.0.0"}"#);
    let mut app = App::stress();
    app.env.updates = UpdateCheck::new(Some(server.url.clone()));
    app.wait_loaded();
    app.open_tab(5);
    app.settle(0.3);
    let rows = app.settings_provider_rows() + 5 + tv_app::subtitle_prefs::ROWS.len();
    for _ in 0..rows + 4 {
        app.press(tv_core::focus::Key::Down);
        app.settle(0.05);
    }
    app.press(tv_core::focus::Key::Select);
    let t = Instant::now();
    while app.env.updates.status != Status::Available("99.0.0".into())
        && t.elapsed() < Duration::from_secs(10)
    {
        app.settle(0.05);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.env.updates.status, Status::Available("99.0.0".into()));
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);
}

#[test]
fn pressing_ok_with_no_url_makes_no_request_and_says_so() {
    let mut app = App::stress();
    app.wait_loaded();
    app.open_tab(5);
    app.settle(0.3);
    let rows = app.settings_provider_rows() + 5 + tv_app::subtitle_prefs::ROWS.len();
    for _ in 0..rows + 4 {
        app.press(tv_core::focus::Key::Down);
        app.settle(0.05);
    }
    app.press(tv_core::focus::Key::Select);
    app.settle(0.2);
    assert_eq!(app.env.updates.status, Status::Off);
}

#[test]
fn the_first_frame_marker_is_written_once_after_a_presented_frame() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("run/first-frame");
    let mut f = FirstFrame::new(Some(path.clone()));
    assert!(!path.exists());
    f.note_presented();
    assert!(path.exists());
    std::fs::remove_file(&path).unwrap();
    f.note_presented();
    assert!(!path.exists());
    FirstFrame::new(None).note_presented();
}

#[test]
fn the_first_frame_marker_is_not_written_for_a_failed_render() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("run/first-frame");
    let mut f = FirstFrame::new(Some(path.clone()));
    f.note_render(false);
    f.note_render(false);
    assert!(!path.exists());
    f.note_render(true);
    assert!(path.exists());
}

#[test]
fn a_stale_first_frame_marker_is_removed_when_the_launcher_starts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("first-frame");
    std::fs::write(&path, b"1\n").unwrap();
    let _f = FirstFrame::new(Some(path.clone()));
    assert!(!path.exists());
}

#[test]
fn the_launcher_writes_no_marker_when_it_cannot_start_a_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("run/first-frame");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tvbench"))
        .env_clear()
        .env("HOME", dir.path())
        .env("XDG_RUNTIME_DIR", dir.path())
        .env("TVBENCH_FIRST_FRAME", &path)
        .env("TVBENCH_CONFIG_DIR", dir.path())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!path.exists());
}

type Boxes = Vec<(String, f32, f32, f32, f32)>;

fn settled(app: &mut App, st: &mut Stage, w: f32, h: f32) -> (Boxes, Vec<Rect>) {
    for _ in 0..16 {
        app.settle(0.5);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
    let p = app.paint(st, w, h);
    (st.r.measured_text_boxes(&p), p.panel_rects())
}

#[test]
fn the_updates_row_fits_at_every_window_size_in_every_state() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let scene = scenes()
        .into_iter()
        .find(|s| s.name == "settings_updates")
        .unwrap();
    let mut failures = Vec::new();
    let states = [
        Status::Failed(
            "Connection refused by the update address and a very long reason follows".into(),
        ),
        Status::Available("12.345.6789-rc1".into()),
        Status::UpToDate,
        Status::Checking,
    ];
    for (w, h) in SIZES {
        for status in &states {
            let mut app = App::stress();
            app.wait_loaded();
            enter(&mut app, &scene).unwrap();
            app.env.updates.status = status.clone();
            let (boxes, rects) = settled(&mut app, &mut st, w, h);
            let on_screen = boxes
                .iter()
                .any(|b| b.0.starts_with("Updates") && b.2 >= 0.0 && b.2 + b.4 <= h);
            if !on_screen {
                failures.push(format!("{w}x{h} {status:?}: Updates row not on screen"));
            }
            let from = rows_from(&scene, &boxes, h);
            for v in violations(&boxes, w, h, from) {
                failures.push(format!("{w}x{h} {status:?}: {v}"));
            }
            let rects: Vec<Rect> = rects.into_iter().filter(|r| r.w > 14.0).collect();
            for v in rect_violations(&boxes, &rects, w, h, from) {
                failures.push(format!("{w}x{h} {status:?}: {v}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
