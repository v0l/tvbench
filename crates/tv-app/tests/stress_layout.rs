use std::sync::Arc;

use glass_bench_core::geom::Rect;
use glass_bench_render::Gpu;
use tv_app::app::{App, RemoteLink};
use tv_app::scenes::{SIZES, enter, rect_violations, rows_from, scenes, violations};
use tv_app::stage::Stage;
use tv_remote::service::{Service, os_rng};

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
fn hints_home_holds_at_phone_sizes() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    for (w, h) in [(390.0, 844.0), (412.0, 900.0)] {
        let scene = scenes()
            .into_iter()
            .find(|s| s.name == "hints_home")
            .unwrap();
        let mut app = App::stress();
        app.wait_loaded();
        enter(&mut app, &scene).unwrap();
        let (boxes, rects) = settled(&mut app, &mut st, w, h);
        let from = rows_from(&scene, &boxes, h);
        for v in violations(&boxes, w, h, from) {
            failures.push(format!("{w}x{h}: {v}"));
        }
        let rects: Vec<Rect> = rects.into_iter().filter(|r| r.w > 14.0).collect();
        for v in rect_violations(&boxes, &rects, w, h, from) {
            failures.push(format!("{w}x{h}: {v}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_screen_holds_awkward_library_data_at_every_window_size() {
    let own_config = tempfile::tempdir().unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(own_config.path().to_path_buf()));
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    for (w, h) in SIZES {
        for scene in scenes() {
            let mut app = App::stress();
            app.attach_remote(RemoteLink {
                service: std::sync::Arc::new(Service::new(os_rng(), None)),
                url: "http://192.168.100.200:8095".into(),
            });
            app.wait_loaded();
            enter(&mut app, &scene).unwrap();
            if scene.name.starts_with("details_") {
                assert!(
                    !app.details_buttons().iter().any(|b| b == "Fix match"),
                    "{}: a metadata mode leaked in from another test",
                    scene.name
                );
            }
            let (boxes, rects) = settled(&mut app, &mut st, w, h);
            let from = rows_from(&scene, &boxes, h);
            for v in violations(&boxes, w, h, from) {
                failures.push(format!("{w}x{h} {}: {v}", scene.name));
            }
            let rect_from = from;
            let rects: Vec<Rect> = rects.into_iter().filter(|r| r.w > 14.0).collect();
            for v in rect_violations(&boxes, &rects, w, h, rect_from) {
                failures.push(format!("{w}x{h} {}: {v}", scene.name));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_phone_remote_row_is_on_screen_in_settings_at_every_window_size() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in SIZES {
        let mut app = App::stress();
        app.attach_remote(RemoteLink {
            service: std::sync::Arc::new(Service::new(os_rng(), None)),
            url: "http://192.168.100.200:8095".into(),
        });
        app.wait_loaded();
        let scene = scenes().into_iter().find(|s| s.name == "settings").unwrap();
        enter(&mut app, &scene).unwrap();
        app.go_to_settings_row(tv_app::view_settings::Pref::Remote);
        let (boxes, _) = settled(&mut app, &mut st, w, h);
        let on_screen = |label: &str| {
            boxes
                .iter()
                .any(|b| b.0.starts_with(label) && b.2 >= 0.0 && b.2 + b.4 <= h)
        };
        assert!(on_screen("Phone remote"), "{w}x{h}: no Phone remote row");
        assert!(on_screen("Code "), "{w}x{h}: no code shown");
    }
}

#[test]
fn the_fix_match_button_stays_inside_the_window_at_every_window_size() {
    let dir = tempfile::tempdir().unwrap();
    {
        let config = tv_store::ConfigStore::open(dir.path()).unwrap();
        tv_core::metadata::enricher::set_mode(&config, "demo", tv_core::metadata::Mode::Tmdb)
            .unwrap();
    }
    tv_app::config::override_config_dir_on_this_thread(Some(dir.path().to_path_buf()));
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    let mut with_button = 0;
    for (w, h) in SIZES {
        for scene in scenes()
            .into_iter()
            .filter(|s| s.name.starts_with("details_"))
        {
            let mut app = App::stress();
            app.wait_loaded();
            enter(&mut app, &scene).unwrap();
            if !app.details_buttons().iter().any(|b| b == "Fix match") {
                continue;
            }
            with_button += 1;
            let (boxes, rects) = settled(&mut app, &mut st, w, h);
            let from = rows_from(&scene, &boxes, h);
            for v in violations(&boxes, w, h, from) {
                failures.push(format!("{w}x{h} {}: {v}", scene.name));
            }
            let rects: Vec<Rect> = rects.into_iter().filter(|r| r.w > 14.0).collect();
            for v in rect_violations(&boxes, &rects, w, h, from) {
                failures.push(format!("{w}x{h} {}: {v}", scene.name));
            }
        }
    }
    tv_app::config::override_config_dir_on_this_thread(None);
    assert!(with_button > 0, "no scene offered Fix match");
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
