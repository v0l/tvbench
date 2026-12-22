use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;

type TextBox = (String, f32, f32, f32, f32);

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

fn overlaps(a: &TextBox, b: &TextBox) -> bool {
    let x = a.1 < b.1 + b.3 - 1.0 && b.1 < a.1 + a.3 - 1.0;
    let y = a.2 < b.2 + b.4 - 1.0 && b.2 < a.2 + a.4 - 1.0;
    x && y
}

fn frame(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<TextBox> {
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, w, h);
    app.step(1.0 / 60.0);
    p.text_boxes()
}

fn settled(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<TextBox> {
    for _ in 0..4 {
        app.settle(0.5);
        frame(app, st, w, h);
    }
    while st.tex.in_flight() > 0 {
        std::thread::yield_now();
        frame(app, st, w, h);
    }
    frame(app, st, w, h)
}

fn inside_window(what: &str, boxes: &[TextBox], w: f32, h: f32) {
    for b in boxes {
        let scrolled_away = what.ends_with("lower row") && b.2 + b.4 <= 0.0;
        if scrolled_away {
            continue;
        }
        assert!(
            b.1 >= -1.0 && b.2 >= -1.0,
            "{what} at {w}x{h}: {:?} starts outside the window at ({}, {})",
            b.0,
            b.1,
            b.2
        );
    }
}

fn chrome_inside(what: &str, boxes: &[TextBox], w: f32, h: f32, rows_from: f32) {
    for b in boxes {
        if b.2 >= rows_from {
            continue;
        }
        assert!(
            b.1 + b.3 <= w + 1.0,
            "{what} at {w}x{h}: {:?} runs past the right edge ({} + {})",
            b.0,
            b.1,
            b.3
        );
    }
}

fn no_overlaps(what: &str, boxes: &[TextBox], w: f32, h: f32) {
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            assert!(
                !overlaps(a, b),
                "{what} at {w}x{h}: {:?} at ({}, {}) overlaps {:?} at ({}, {})",
                a.0,
                a.1,
                a.2,
                b.0,
                b.1,
                b.2
            );
        }
    }
}

fn visible(boxes: Vec<TextBox>, w: f32, h: f32) -> Vec<TextBox> {
    boxes
        .into_iter()
        .filter(|b| b.1 + b.3 > 0.0 && b.1 < w && b.2 >= 0.0 && b.2 + b.4 <= h)
        .collect()
}

fn check(what: &str, app: &mut App, st: &mut Stage, w: f32, h: f32, scale_rows: bool) {
    let boxes = settled(app, st, w, h);
    inside_window(what, &boxes, w, h);
    chrome_inside(
        what,
        &boxes,
        w,
        h,
        if scale_rows {
            tv_app::scenes::chrome_bottom(&boxes)
        } else {
            h
        },
    );
    no_overlaps(what, &visible(boxes, w, h), w, h);
}

fn go(app: &mut App, keys: &[Key]) {
    for k in keys {
        app.press(*k);
        app.settle(0.3);
    }
    app.wait_loaded();
}

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

#[test]
fn home_lays_out_at_every_window_shape() {
    let mut st = stage();
    for (w, h) in SIZES {
        let mut app = App::new();
        app.wait_loaded();
        for step in 0..4 {
            check(
                &format!("home after {step} downs"),
                &mut app,
                &mut st,
                w,
                h,
                true,
            );
            go(&mut app, &[Key::Down]);
        }
    }
}

#[test]
fn details_lay_out_at_every_window_shape() {
    let mut st = stage();
    for (w, h) in SIZES {
        let mut app = App::new();
        app.wait_loaded();
        go(&mut app, &[Key::Down, Key::Down, Key::Select]);
        assert_eq!(app.details_open(), 1);
        check("details", &mut app, &mut st, w, h, false);
        go(&mut app, &[Key::Down, Key::Right]);
        check("details lower row", &mut app, &mut st, w, h, false);
    }
}

#[test]
fn search_lays_out_at_every_window_shape() {
    let mut st = stage();
    for (w, h) in SIZES {
        let mut app = App::new();
        app.wait_loaded();
        go(
            &mut app,
            &[Key::Up, Key::Up, Key::Up, Key::Left, Key::Select],
        );
        assert_eq!(app.screen_name(), "search");
        check("search empty", &mut app, &mut st, w, h, false);
        app.type_text("ligh");
        app.wait_loaded();
        check("search results", &mut app, &mut st, w, h, false);
    }
}

#[test]
fn settings_lay_out_at_every_window_shape() {
    let mut st = stage();
    for (w, h) in SIZES {
        let mut app = App::new();
        app.wait_loaded();
        go(
            &mut app,
            &[
                Key::Up,
                Key::Up,
                Key::Right,
                Key::Right,
                Key::Right,
                Key::Right,
                Key::Right,
                Key::Select,
            ],
        );
        assert_eq!(app.screen_name(), "settings");
        check("settings", &mut app, &mut st, w, h, false);
    }
}

#[test]
fn library_lays_out_at_every_window_shape() {
    let mut st = stage();
    for (w, h) in SIZES {
        let mut app = App::new();
        app.wait_loaded();
        go(&mut app, &[Key::Up, Key::Up, Key::Right, Key::Select]);
        assert_eq!(app.screen_name(), "movies");
        check("library", &mut app, &mut st, w, h, false);
        go(&mut app, &[Key::Down, Key::Right]);
        check("library focus", &mut app, &mut st, w, h, false);
    }
}

#[test]
fn screensaver_lays_out_at_every_window_shape() {
    let mut st = stage();
    for (w, h) in SIZES {
        let mut app = App::new();
        app.wait_loaded();
        app.idle_override = Some(1.0);
        app.settle(2.0);
        assert!(app.saver_active());
        check("screensaver", &mut app, &mut st, w, h, false);
    }
}

#[test]
fn setup_lays_out_at_every_window_shape() {
    use tv_app::setup_boot;
    use tv_core::setup::fakes::{
        FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs,
    };
    let mut st = stage();
    for (w, h) in SIZES {
        let dir = std::env::temp_dir().join(format!("tvb-layout-setup-{}", std::process::id()));
        let jelly = FakeBackend::new().with_found(vec![
            fake_found(
                "Living room server with a rather long name indeed",
                "http://192.168.1.20:8096",
            ),
            fake_found("Garage", "http://192.168.1.31:8096"),
            fake_found("Attic", "http://192.168.1.32:8096"),
            fake_found("Cellar", "http://192.168.1.33:8096"),
            fake_found("Shed", "http://192.168.1.34:8096"),
        ]);
        let conns = fake_connectors(
            Arc::new(jelly),
            Arc::new(FakeBackend::new()),
            Arc::new(FakeBackend::new()),
        );
        let runner = setup_boot::runner(Arc::new(FakeNetwork::wired()), conns.clone(), dir.clone());
        let factory = setup_boot::factory(fake_specs(), conns, dir.clone());
        let mut app = App::new();
        app.begin_setup(runner, factory);
        let t = std::time::Instant::now();
        while app.setup_editor().is_none_or(|e| e.detected().len() < 5)
            && t.elapsed() < std::time::Duration::from_secs(20)
        {
            app.step(1.0 / 60.0);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        check("setup grid", &mut app, &mut st, w, h, false);
        for k in 0..9 {
            app.press(Key::Down);
            check(
                &format!("setup grid focus {k}"),
                &mut app,
                &mut st,
                w,
                h,
                false,
            );
        }
        for _ in 0..9 {
            app.press(Key::Up);
        }
        app.press(Key::Select);
        check("setup quick connect", &mut app, &mut st, w, h, false);
        for _ in 0..30 {
            app.step(1.0 / 60.0);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        app.press(Key::Back);
        app.press(Key::Right);
        app.press(Key::Right);
        app.press(Key::Select);
        check("setup form", &mut app, &mut st, w, h, false);
        app.press(Key::Select);
        check("setup keyboard", &mut app, &mut st, w, h, false);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn setup_add_another_and_skip_cards_lay_out_at_every_window_shape() {
    use tv_app::setup_boot;
    use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_specs};
    let mut st = stage();
    for (w, h) in SIZES {
        let dir = std::env::temp_dir().join(format!("tvb-layout-setup2-{}", std::process::id()));
        let conns = fake_connectors(
            Arc::new(FakeBackend::new()),
            Arc::new(FakeBackend::new()),
            Arc::new(FakeBackend::new()),
        );
        let runner = setup_boot::runner(Arc::new(FakeNetwork::wired()), conns.clone(), dir.clone());
        let factory = setup_boot::factory(fake_specs(), conns, dir.clone());
        let mut app = App::new();
        app.begin_setup(runner, factory);
        let t = std::time::Instant::now();
        while !matches!(app.setup_screen(), Some(tv_core::setup::Screen::Sources))
            && t.elapsed() < std::time::Duration::from_secs(20)
        {
            app.step(1.0 / 60.0);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        for _ in 0..8 {
            app.press(Key::Right);
        }
        check("setup skip card focused", &mut app, &mut st, w, h, false);
        app.press(Key::Select);
        let t = std::time::Instant::now();
        while !matches!(
            app.setup_screen(),
            Some(tv_core::setup::Screen::Done { .. })
        ) && t.elapsed() < std::time::Duration::from_secs(20)
        {
            app.step(1.0 / 60.0);
        }
        let boxes = frame(&mut app, &mut st, w, h);
        assert!(
            app.in_setup(),
            "setup left before the done card was painted"
        );
        inside_window("setup done without sources", &boxes, w, h);
        chrome_inside("setup done without sources", &boxes, w, h, h);
        no_overlaps("setup done without sources", &visible(boxes, w, h), w, h);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn resizing_mid_run_relayouts_without_a_restart() {
    let mut st = stage();
    let mut app = App::new();
    app.wall_clock = Box::new(|| "12:00".to_string());
    app.wait_loaded();
    go(&mut app, &[Key::Down, Key::Right, Key::Right, Key::Down]);
    let focus_before = app.screen_name();
    let mut last: Option<Vec<TextBox>> = None;
    for (w, h) in [
        (1920.0, 1080.0),
        (5120.0, 1440.0),
        (1080.0, 1920.0),
        (1280.0, 720.0),
        (1920.0, 1080.0),
    ] {
        let boxes = settled(&mut app, &mut st, w, h);
        inside_window("resize", &boxes, w, h);
        no_overlaps("resize", &visible(boxes.clone(), w, h), w, h);
        assert_eq!(app.screen_name(), focus_before);
        if let Some(prev) = &last {
            assert_ne!(prev.len() + boxes.len(), 0);
        }
        last = Some(boxes);
    }
    let first = settled(&mut app, &mut st, 1920.0, 1080.0);
    let again = settled(&mut app, &mut st, 1920.0, 1080.0);
    assert_eq!(first, again, "a size seen twice lays out the same way");
}

#[test]
fn backdrop_covers_the_whole_window_at_every_shape() {
    use tv_app::layout::Layout;
    for (w, h) in SIZES {
        let l = Layout::new(w, h, 0);
        assert!(l.full.x <= 0.01 && l.full.y <= 0.01);
        assert!(l.full.right() >= l.w - 0.01 && l.full.bottom() >= l.h - 0.01);
        assert!((l.w * l.scale - w).abs() < 0.5 && (l.h * l.scale - h).abs() < 0.5);
    }
}

fn satellite_app(n: usize) -> App {
    use tv_core::registry::{ProviderEntry, Registry};
    use tv_providers::iptv::Iptv;
    let mut list = String::from("#EXTM3U\n");
    for i in 0..n {
        list.push_str(&format!(
            "#EXTINF:-1 tvg-id=\"{i}\" tvg-chno=\"{i}\" group-title=\"tv\",BBC One Wales {i} HD\nhttp://box:8875/?freq=10847&pids={i}\n"
        ));
    }
    let path = std::env::temp_dir().join(format!("tvb-layout-sat-{}.m3u", std::process::id()));
    std::fs::write(&path, list).unwrap();
    let mut r = Registry::new();
    let entry = ProviderEntry {
        id: "sat".into(),
        kind: "iptv".into(),
        enabled: true,
        name: Some("Satellite".into()),
        url: None,
        path: None,
        credentials: None,
        options: Default::default(),
    };
    r.add_instance(
        entry,
        Arc::new(Iptv::new("sat", "Satellite", path.to_str().unwrap(), None)),
    );
    App::with_data(tv_app::data::Data::new(r))
}

#[test]
fn a_focused_search_result_keeps_its_title_clear_of_the_provider_line() {
    let mut st = stage();
    let mut shapes = SIZES.to_vec();
    shapes.extend([(390.0, 844.0), (412.0, 900.0)]);
    for (w, h) in shapes {
        let mut app = satellite_app(40);
        app.wait_loaded();
        go(
            &mut app,
            &[Key::Up, Key::Up, Key::Up, Key::Left, Key::Select],
        );
        assert_eq!(app.screen_name(), "search");
        app.type_text("bbc");
        app.wait_loaded();
        assert_eq!(app.search_results().len(), 40);
        go(
            &mut app,
            &[
                Key::Down,
                Key::Down,
                Key::Down,
                Key::Down,
                Key::Down,
                Key::Right,
                Key::Right,
                Key::Right,
            ],
        );
        for step in 0..12 {
            let boxes = visible(frame(&mut app, &mut st, w, h), w, h);
            assert!(
                boxes.iter().any(|b| b.0 == "Satellite"),
                "{w}x{h} no provider line"
            );
            no_overlaps(&format!("focused result frame {step}"), &boxes, w, h);
        }
    }
}
