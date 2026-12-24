use std::sync::Arc;

mod registry;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Button, Event};
use tv_app::app::App;
use tv_app::nav::Destination;
#[cfg(feature = "os")]
use tv_core::netfake::FakeBackend;
use tv_core::registry::MemoryCredentials;
use tv_core::sources::Book;

#[derive(Clone, Copy, Debug)]
enum Way {
    Key,
    Escape,
    Remote,
    Pill,
    Pointer,
    MouseBack,
    EdgeSwipe,
    TwoFingerTap,
}

const WAYS: [Way; 8] = [
    Way::Key,
    Way::Escape,
    Way::Remote,
    Way::Pill,
    Way::Pointer,
    Way::MouseBack,
    Way::EdgeSwipe,
    Way::TwoFingerTap,
];

fn touch(a: &mut App, id: u64, phase: glass_bench_core::input::TouchPhase, x: f32, y: f32) {
    a.input(Event::Touch {
        id,
        phase,
        at: glass_bench_core::input::Point { x, y },
    });
}

fn edge_swipe(a: &mut App) {
    use glass_bench_core::input::TouchPhase::*;
    a.set_input_width(1280.0);
    touch(a, 1, Started, 8.0, 300.0);
    touch(a, 1, Moved, 60.0, 305.0);
    touch(a, 1, Moved, 300.0, 310.0);
    touch(a, 1, Ended, 300.0, 310.0);
}

fn two_finger_tap(a: &mut App) {
    use glass_bench_core::input::TouchPhase::*;
    a.set_input_width(1280.0);
    touch(a, 1, Started, 500.0, 300.0);
    a.input_tick(0.05);
    touch(a, 2, Started, 600.0, 300.0);
    a.input_tick(0.05);
    touch(a, 2, Ended, 600.0, 300.0);
    touch(a, 1, Ended, 500.0, 300.0);
}

fn pointer_button(a: &mut App, button: Button) {
    a.input(Event::PointerMoved(glass_bench_core::input::Point {
        x: 400.0,
        y: 300.0,
    }));
    for down in [true, false] {
        a.input(Event::PointerButton { button, down });
    }
}

fn back(a: &mut App, way: Way) {
    match way {
        Way::Key => a.press(Key::Back),
        Way::Remote => a.remote_command(tv_remote::Command::Key {
            key: tv_remote::RemoteKey::Back,
        }),
        Way::Pill => {
            if a.playing.is_none() {
                a.input(Event::PointerMoved(glass_bench_core::input::Point {
                    x: 300.0,
                    y: 300.0,
                }));
                paint_at(a, 1280.0, 720.0);
            }
            if a.back_control_rect().is_some() && a.playing.is_none() {
                let p = centre_of(a);
                click(a, p);
            } else {
                pointer_button(a, Button::Right);
            }
        }
        Way::Escape => {
            for down in [true, false] {
                a.input(Event::Key {
                    key: glass_bench_core::input::KeyName::Escape,
                    down,
                    mods: glass_bench_core::input::Mods::default(),
                    repeat: false,
                });
            }
        }
        Way::Pointer => pointer_button(a, Button::Right),
        Way::MouseBack => pointer_button(a, Button::Back),
        Way::EdgeSwipe => edge_swipe(a),
        Way::TwoFingerTap => two_finger_tap(a),
    }
    a.settle(0.3);
}

fn back_until(a: &mut App, way: Way, tries: usize, gone: impl Fn(&App) -> bool) -> bool {
    for _ in 0..tries {
        if gone(a) {
            return true;
        }
        back(a, way);
    }
    gone(a)
}

fn home() -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn paint_at(a: &mut App, w: f32, h: f32) {
    let mut st =
        tv_app::stage::Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap()))
            .unwrap();
    for _ in 0..3 {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(&mut st, w, h);
        a.step(1.0 / 60.0);
    }
}

fn click(a: &mut App, p: glass_bench_core::input::Point) {
    a.settle(1.0);
    a.input(Event::PointerMoved(p));
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: Button::Left,
            down,
        });
    }
    a.settle(0.3);
}

fn centre_of(a: &App) -> glass_bench_core::input::Point {
    let r = a.back_control_rect().expect("a visible back control");
    let lay = a.env.layout;
    glass_bench_core::input::Point {
        x: (r.x + r.w * 0.5) * lay.scale,
        y: (r.y + r.h * 0.5) * lay.scale,
    }
}

#[test]
fn the_pushed_views_show_a_back_control_to_the_pointer_and_clicking_it_leaves() {
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut a = home();
        #[cfg(feature = "os")]
        {
            a.env.net_backend = Arc::new(FakeBackend::pi());
            a.input(Event::PointerMoved(glass_bench_core::input::Point {
                x: 300.0,
                y: 300.0,
            }));
            a.open_network();
            a.settle(1.0);
            paint_at(&mut a, w, h);
            assert!(a.back_control_rect().is_some(), "network {w}x{h}");
            for _ in 0..6 {
                if a.network().is_none() {
                    break;
                }
                paint_at(&mut a, w, h);
                let p = centre_of(&a);
                click(&mut a, p);
            }
            assert!(a.network().is_none(), "network {w}x{h}");
        }

        a.input(Event::PointerMoved(glass_bench_core::input::Point {
            x: 300.0,
            y: 300.0,
        }));
        a.open_tuner_with(Vec::new());
        paint_at(&mut a, w, h);
        for _ in 0..3 {
            if !a.panel_open() {
                break;
            }
            paint_at(&mut a, w, h);
            let p = centre_of(&a);
            click(&mut a, p);
        }
        assert!(!a.panel_open(), "tuner {w}x{h}");

        a.open_tab(Destination::Movies.index());
        a.wait_loaded();
        a.settle(0.5);
        a.press(Key::Down);
        a.settle(0.3);
        a.press(Key::Select);
        a.wait_loaded();
        a.settle(1.0);
        a.input(Event::PointerMoved(glass_bench_core::input::Point {
            x: 310.0,
            y: 310.0,
        }));
        paint_at(&mut a, w, h);
        assert_eq!(a.details_open(), 1);
        let p = centre_of(&a);
        click(&mut a, p);
        a.settle(1.0);
        assert_eq!(a.details_open(), 0, "details {w}x{h}");
    }
}

#[cfg(feature = "os")]
#[test]
fn a_text_field_that_owns_back_still_lets_back_leave() {
    for way in WAYS {
        let mut a = home();
        a.env.net_backend = Arc::new(FakeBackend::wifi_only());
        a.open_network();
        a.settle(1.0);
        for _ in 0..4 {
            a.press(Key::Select);
            a.settle(0.3);
            if a.network().is_some_and(|n| n.in_text_entry()) {
                break;
            }
        }
        assert!(
            back_until(&mut a, way, 12, |a| a.network().is_none()),
            "{way:?}"
        );
    }
}

#[test]
fn the_settings_second_level_goes_back_by_key_and_pointer() {
    for way in WAYS {
        let mut a = home();
        a.open_tab(Destination::Settings.index());
        a.wait_loaded();
        a.settle(0.5);
        a.press(Key::Down);
        a.press(Key::Select);
        a.settle(0.3);
        assert!(
            back_until(&mut a, way, 4, |a| a.menu_has_focus()),
            "{way:?}"
        );
    }
}

fn write_png_still(
    st: &mut tv_app::stage::Stage,
    a: &mut App,
    w: f32,
    h: f32,
    dir: &str,
    name: &str,
) {
    for _ in 0..4 {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let path = std::path::Path::new(dir).join(format!("back_{name}_{w}x{h}.png"));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    assert!(
        a.back_control_rect().is_some(),
        "{name} {w}x{h} shows the back control"
    );
}

fn pointer_on(a: &mut App) {
    a.input(Event::PointerMoved(glass_bench_core::input::Point {
        x: 300.0,
        y: 300.0,
    }));
}

#[test]
fn the_back_control_writes_stills() {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    let mut st =
        tv_app::stage::Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap()))
            .unwrap();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        #[cfg(feature = "os")]
        {
            let mut a = home();
            a.env.net_backend = Arc::new(FakeBackend::pi());
            pointer_on(&mut a);
            a.open_network();
            a.settle(1.0);
            write_png_still(&mut st, &mut a, w, h, &dir, "network");
        }

        for tab in [
            Destination::Movies,
            Destination::Library,
            Destination::Search,
        ] {
            let mut a = App::stress();
            a.wait_loaded();
            a.open_tab(tab.index());
            a.wait_loaded();
            let id = tv_app::scenes::find(&a, tv_app::scenes::MANY_SEASONS).unwrap();
            a.open_details(&id);
            a.settle(1.0);
            pointer_on(&mut a);
            write_png_still(
                &mut st,
                &mut a,
                w,
                h,
                &dir,
                &format!("details_{}", tab.name()),
            );
        }

        let mut a = home();
        a.open_tuner_with(vec![("Dish".into(), Vec::new())]);
        pointer_on(&mut a);
        write_png_still(&mut st, &mut a, w, h, &dir, "tuner");

        #[cfg(feature = "os")]
        {
            let mut a = setup_app(tv_core::setup::fakes::FakeNetwork::wireless("pw"));
            wait_for(&mut a, "wifi list", |a| screen_is(a, "WifiList"));
            a.press(Key::Select);
            wait_for(&mut a, "wifi password", |a| screen_is(a, "WifiPassword"));
            pointer_on(&mut a);
            write_png_still(&mut st, &mut a, w, h, &dir, "setup_password");
        }

        let mut a = setup_app(tv_core::setup::fakes::FakeNetwork::wired());
        wait_for(&mut a, "sources", |a| {
            a.setup_editor().is_some_and(|e| e.detected().len() >= 2)
        });
        for _ in 0..2 {
            a.press(Key::Right);
        }
        a.press(Key::Select);
        pointer_on(&mut a);
        write_png_still(&mut st, &mut a, w, h, &dir, "setup_sources_form");

        let mut a = future_programme_app();
        a.press(Key::Right);
        a.press(Key::Select);
        a.settle(0.3);
        pointer_on(&mut a);
        write_png_still(&mut st, &mut a, w, h, &dir, "live_panel");
    }
}

#[test]
fn every_pushed_view_in_the_registry_has_a_back_check() {
    let src = include_str!("back_navigation.rs");
    let setup = if cfg!(feature = "os") {
        "the_network_view_goes_back_by_key_and_pointer"
    } else {
        "first_run_setup_goes_back_at_every_step_by_every_route"
    };
    let table: Vec<(String, &str)> = [
        ("AboutView", "the_about_panel_goes_back_by_every_route"),
        (
            "DetailsView",
            "the_details_view_goes_back_by_key_and_pointer",
        ),
        (
            "FixMatchView",
            "the_fix_match_view_goes_back_by_key_and_pointer",
        ),
        (
            "PlaybackOptionsView",
            "the_playback_options_panel_goes_back_by_every_route",
        ),
        (
            "ShareView",
            "the_share_sources_page_goes_back_by_every_route",
        ),
        (
            "LiveProgrammePanel",
            "the_live_grid_future_programme_panel_goes_back_by_every_route",
        ),
        ("LogsView", "the_logs_panel_goes_back_by_every_route"),
        (
            "MetadataView",
            "the_metadata_screen_goes_back_by_key_and_pointer",
        ),
        ("PowerView", "the_power_menu_goes_back_by_every_route"),
        ("NetworkView", setup),
        ("Playback", "the_player_goes_back_by_key_and_pointer"),
        ("ScanScreen", "the_scan_panel_goes_back_by_every_route"),
        (
            "SetupView",
            "first_run_setup_goes_back_at_every_step_by_every_route",
        ),
        (
            "SourceFlow",
            "the_source_editor_goes_back_by_key_and_pointer",
        ),
        ("TunerView", "the_tuner_panel_goes_back_by_key_and_pointer"),
    ]
    .iter()
    .map(|(m, t)| (m.to_string(), *t))
    .collect();
    let n =
        registry::assert_covered_by_tests("pushed views", registry::pushed_views(), &table, src);
    assert_eq!(n, 15);
}

#[test]
fn the_details_view_goes_back_by_key_and_pointer() {
    for way in WAYS {
        let mut a = home();
        a.open_tab(Destination::Movies.index());
        a.wait_loaded();
        a.settle(0.5);
        a.press(Key::Down);
        a.settle(0.3);
        a.press(Key::Select);
        a.wait_loaded();
        a.settle(1.0);
        assert_eq!(a.details_open(), 1, "{way:?}");
        assert!(
            back_until(&mut a, way, 3, |a| a.details_open() == 0),
            "{way:?}"
        );
    }
}

#[test]
fn the_player_goes_back_by_key_and_pointer() {
    for way in WAYS {
        let mut a = home();
        a.press(Key::Down);
        a.settle(0.3);
        a.use_fake_player();
        a.press(Key::Up);
        a.settle(0.3);
        a.press(Key::Select);
        a.settle(0.5);
        assert!(a.playing.is_some(), "{way:?}");
        assert!(
            back_until(&mut a, way, 6, |a| a.playing.is_none()),
            "{way:?}"
        );
    }
}

#[test]
fn the_metadata_screen_goes_back_by_key_and_pointer() {
    for way in WAYS {
        let dir = std::env::temp_dir().join(format!("tvb-back-meta-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        tv_app::config::override_config_dir_on_this_thread(Some(dir));
        let mut a = home();
        a.open_metadata();
        assert!(a.panel_open(), "{way:?}");
        assert!(back_until(&mut a, way, 3, |a| !a.panel_open()), "{way:?}");
    }
    tv_app::config::override_config_dir_on_this_thread(None);
}

#[test]
fn the_playback_options_panel_goes_back_by_every_route() {
    for way in WAYS {
        let mut a = home();
        a.use_planner(Arc::new(|_| Ok(Vec::new())));
        let item = tv_core::media::MediaItem::new(
            tv_core::media::MediaId::new("demo", "x"),
            tv_core::media::MediaKind::Movie,
            "Evening Orchestra",
        );
        a.open_playback_options(item);
        assert!(a.panel_open(), "{way:?}");
        assert!(back_until(&mut a, way, 3, |a| !a.panel_open()), "{way:?}");
    }
}

#[test]
fn the_share_sources_page_goes_back_by_every_route() {
    for way in WAYS {
        let mut a = home();
        a.open_share(tv_app::view_share::Discovery::Known(Vec::new()));
        assert!(a.panel_open(), "{way:?}");
        assert!(back_until(&mut a, way, 3, |a| !a.panel_open()), "{way:?}");
    }
}

#[test]
fn the_fix_match_view_goes_back_by_key_and_pointer() {
    for way in WAYS {
        let dir = std::env::temp_dir().join(format!("tvb-back-fix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        tv_app::config::override_config_dir_on_this_thread(Some(dir));
        let mut a = home();
        let item = tv_core::media::MediaItem::new(
            tv_core::media::MediaId::new("demo", "x"),
            tv_core::media::MediaKind::Movie,
            "Evening Orchestra",
        );
        a.open_fix_match(item);
        assert!(a.panel_open(), "{way:?}");
        assert!(back_until(&mut a, way, 3, |a| !a.panel_open()), "{way:?}");
    }
    tv_app::config::override_config_dir_on_this_thread(None);
}

#[test]
fn the_metadata_and_fix_match_views_show_one_back_pill_and_no_second_back_row() {
    let dir = std::env::temp_dir().join(format!("tvb-back-pill-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(dir));
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut a = home();
        a.input(Event::PointerMoved(glass_bench_core::input::Point {
            x: 300.0,
            y: 300.0,
        }));
        a.open_metadata();
        a.settle(0.5);
        paint_at(&mut a, w, h);
        assert!(a.back_control_rect().is_some(), "metadata {w}x{h}");
        assert!(
            a.panel_rows().iter().all(|r| r.title != "Back"),
            "metadata {w}x{h}"
        );
        a.press(Key::Back);
        a.settle(0.3);
        let item = tv_core::media::MediaItem::new(
            tv_core::media::MediaId::new("demo", "x"),
            tv_core::media::MediaKind::Movie,
            "Evening Orchestra",
        );
        a.open_fix_match(item);
        a.settle(0.5);
        paint_at(&mut a, w, h);
        assert!(a.back_control_rect().is_some(), "fixmatch {w}x{h}");
        assert!(
            a.panel_rows().iter().all(|r| r.title != "Back"),
            "fixmatch {w}x{h}"
        );
    }
    tv_app::config::override_config_dir_on_this_thread(None);
}

#[test]
fn every_panel_the_app_opens_has_a_back_check() {
    let src = include_str!("back_navigation.rs");
    let table: Vec<(String, &str)> = [
        ("AboutView", "the_about_panel_goes_back_by_every_route"),
        (
            "FixMatchView",
            "the_fix_match_view_goes_back_by_key_and_pointer",
        ),
        (
            "PlaybackOptionsView",
            "the_playback_options_panel_goes_back_by_every_route",
        ),
        (
            "ShareView",
            "the_share_sources_page_goes_back_by_every_route",
        ),
        ("LogsView", "the_logs_panel_goes_back_by_every_route"),
        (
            "MetadataView",
            "the_metadata_screen_goes_back_by_key_and_pointer",
        ),
        ("PowerView", "the_power_menu_goes_back_by_every_route"),
        ("ScanScreen", "the_scan_panel_goes_back_by_every_route"),
        ("TunerView", "the_tuner_panel_goes_back_by_key_and_pointer"),
    ]
    .iter()
    .map(|(m, t)| (m.to_string(), *t))
    .collect();
    let n = registry::assert_covered_by_tests("panels", panel_types_in_source(), &table, src);
    assert_eq!(n, 9);
}

fn panel_types_in_source() -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                for l in std::fs::read_to_string(&p).unwrap().lines() {
                    if let Some(rest) = l.strip_prefix("impl Panel for ") {
                        out.push(rest.trim_end_matches(" {").to_string());
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut out,
    );
    out
}

#[test]
fn the_logs_panel_goes_back_by_every_route() {
    for way in WAYS {
        let dir = std::env::temp_dir().join(format!("tvb-back-logs-{}", std::process::id()));
        std::fs::create_dir_all(tv_app::logging::log_dir(&dir)).unwrap();
        tv_app::config::override_config_dir_on_this_thread(Some(dir));
        let mut a = home();
        a.open_logs();
        assert!(a.panel_open(), "{way:?}");
        assert!(back_until(&mut a, way, 3, |a| !a.panel_open()), "{way:?}");
    }
    tv_app::config::override_config_dir_on_this_thread(None);
}

#[test]
fn the_power_menu_goes_back_by_every_route() {
    #[cfg(feature = "os")]
    for way in WAYS {
        let mut a = home();
        a.open_power_menu_at(std::env::temp_dir().join("tvb-back-power-none"));
        assert!(a.panel_open(), "{way:?}");
        assert!(back_until(&mut a, way, 3, |a| !a.panel_open()), "{way:?}");
    }
}

#[test]
fn the_about_panel_goes_back_by_every_route() {
    for page in [
        tv_app::view_about::Page::Donate,
        tv_app::view_about::Page::Source,
        tv_app::view_about::Page::Remote,
        tv_app::view_about::Page::Licences,
    ] {
        for way in WAYS {
            let mut a = home();
            a.open_about(page);
            assert!(a.panel_open(), "{way:?}");
            assert!(
                back_until(&mut a, way, 3, |a| !a.panel_open()),
                "{page:?} {way:?}"
            );
        }
    }
}

#[test]
fn the_scan_panel_goes_back_by_every_route() {
    use tv_providers::tuner::progress::{Board, Phase};
    for way in WAYS {
        let mut a = home();
        let view = tv_providers::tuner::connector::ScanView {
            generation: 1,
            running: false,
            phase: Phase::Finished,
            done: 0,
            total: 0,
            found: 0,
            label: String::new(),
            lines: Arc::new(Vec::new()),
            error: None,
            error_detail: None,
            board: Board::new(0, 2500),
            rev: 1,
            now_ms: 1000,
        };
        a.open_scan_showing(view);
        assert!(a.panel_open(), "{way:?}");
        assert!(back_until(&mut a, way, 3, |a| !a.panel_open()), "{way:?}");
    }
}

#[test]
fn the_tuner_panel_goes_back_by_key_and_pointer() {
    for way in WAYS {
        let mut a = home();
        a.open_tuner_with(Vec::new());
        assert!(a.panel_open(), "{way:?}");
        assert!(back_until(&mut a, way, 3, |a| !a.panel_open()), "{way:?}");
    }
}

#[cfg(feature = "os")]
#[test]
fn the_network_view_goes_back_by_key_and_pointer() {
    for way in WAYS {
        let mut a = home();
        a.env.net_backend = Arc::new(FakeBackend::pi());
        a.open_network();
        a.settle(1.0);
        assert!(a.network().is_some(), "{way:?}");
        assert!(
            back_until(&mut a, way, 6, |a| a.network().is_none()),
            "{way:?}"
        );
    }
}

#[test]
fn the_source_editor_goes_back_by_key_and_pointer() {
    for way in WAYS {
        let dir = std::env::temp_dir().join(format!("tvb-back-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut a = App::stress();
        a.book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
        a.wait_loaded();
        a.open_tab(Destination::Settings.index());
        a.settle(0.3);
        let add_row = a.settings_provider_rows() - 1;
        for _ in 0..100 {
            let now = a.focused().unwrap().0;
            if now == add_row {
                break;
            }
            a.press(if now < add_row { Key::Down } else { Key::Up });
        }
        a.press(Key::Select);
        assert!(a.in_sources(), "{way:?}");
        assert!(back_until(&mut a, way, 6, |a| !a.in_sources()), "{way:?}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn setup_app(net: tv_core::setup::fakes::FakeNetwork) -> App {
    use tv_app::setup_boot;
    use tv_core::setup::fakes::{FakeBackend, fake_connectors, fake_found, fake_specs};
    let dir = std::env::temp_dir().join(format!("tvb-back-setup-{}", std::process::id()));
    let jelly = FakeBackend::new().with_found(vec![
        fake_found("Living room", "http://192.168.1.20:8096"),
        fake_found("Garage", "http://192.168.1.31:8096"),
    ]);
    let conns = fake_connectors(
        Arc::new(jelly),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = setup_boot::runner(Arc::new(net), conns.clone(), dir.clone());
    let factory = setup_boot::factory(fake_specs(), conns, dir);
    let mut a = App::new();
    a.begin_setup(runner, factory);
    a
}

fn wait_for(a: &mut App, what: &str, ready: impl Fn(&App) -> bool) {
    tv_wait::until(what, || {
        a.step(1.0 / 60.0);
        ready(a)
    });
}

#[cfg(feature = "os")]
fn screen_is(a: &App, name: &str) -> bool {
    a.setup_screen()
        .is_some_and(|s| format!("{s:?}").starts_with(name))
}

#[test]
fn first_run_setup_goes_back_at_every_step_by_every_route() {
    for way in WAYS {
        #[cfg(feature = "os")]
        {
            let mut a = setup_app(tv_core::setup::fakes::FakeNetwork::wireless("pw"));
            wait_for(&mut a, "wifi list", |a| screen_is(a, "WifiList"));
            a.press(Key::Select);
            wait_for(&mut a, "wifi password", |a| screen_is(a, "WifiPassword"));
            back(&mut a, way);
            wait_for(&mut a, "back to the list", |a| screen_is(a, "WifiList"));
            assert!(a.in_setup(), "{way:?}");
        }

        let mut a = setup_app(tv_core::setup::fakes::FakeNetwork::wired());
        wait_for(&mut a, "sources", |a| {
            a.setup_editor().is_some_and(|e| e.detected().len() >= 2)
        });
        for _ in 0..2 {
            a.press(Key::Right);
        }
        a.press(Key::Select);
        assert!(
            matches!(
                a.setup_editor().map(|e| &e.stage),
                Some(tv_core::sources::editor::Stage::Form { .. })
            ),
            "{way:?}"
        );
        back(&mut a, way);
        assert!(
            matches!(
                a.setup_editor().map(|e| &e.stage),
                Some(tv_core::sources::editor::Stage::Pick { .. })
            ),
            "back from the form returns to the type list {way:?}"
        );
    }
}

fn future_programme_app() -> App {
    use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
    use tv_core::media::MediaId;
    let t = tv_app::view_details::now_secs();
    let channels = (1..=4)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("demo", format!("channel-{i}")),
                i as u32,
                &format!("Channel {i}"),
            );
            c.events = vec![
                EpgEvent::new(t - 7200, t - 3600, &format!("Earlier {i}")),
                EpgEvent::new(t - 600, t + 1800, &format!("On now {i}")),
                EpgEvent::new(t + 1800, t + 5400, &format!("Later {i}")),
            ];
            c.guide_loaded = true;
            c
        })
        .collect();
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(EpgModel::new(channels, t, 3 * 3600));
    a.settle(0.3);
    a
}

#[test]
fn the_live_grid_future_programme_panel_goes_back_by_every_route() {
    for way in WAYS {
        let mut a = future_programme_app();
        a.press(Key::Right);
        a.press(Key::Select);
        a.settle(0.2);
        assert!(a.live_view().unwrap().panel.is_some(), "{way:?}");
        back(&mut a, way);
        assert!(a.live_view().unwrap().panel.is_none(), "{way:?}");
        assert_eq!(a.screen_name(), "live", "{way:?}");
    }
}

#[test]
fn the_programme_is_over_toast_does_not_trap_back() {
    for way in WAYS {
        let mut a = future_programme_app();
        a.press(Key::Left);
        a.press(Key::Select);
        assert_eq!(
            a.toast_text(),
            Some(tv_app::view_live::PAST_REASON),
            "{way:?}"
        );
        assert!(
            back_until(&mut a, way, 4, |a| a.menu_has_focus()),
            "{way:?}"
        );
    }
}

#[test]
fn search_goes_back_to_the_menu_and_keeps_the_query() {
    for way in WAYS {
        let mut a = home();
        a.open_tab(Destination::Search.index());
        a.type_text("a");
        assert_eq!(a.search_query(), "a");
        assert!(
            back_until(&mut a, way, 3, |a| a.menu_has_focus()),
            "{way:?}"
        );
        assert_eq!(
            a.search_query(),
            "a",
            "Back leaves the field and keeps the text {way:?}"
        );
        let mut b = home();
        b.open_tab(Destination::Search.index());
        assert!(
            back_until(&mut b, way, 3, |a| a.menu_has_focus()),
            "empty {way:?}"
        );
    }
}

fn idle_home() -> App {
    let mut a = home();
    a.idle_override = Some(10.0);
    a.press(Key::Up);
    a.press(Key::Down);
    a.settle(11.0);
    assert!(a.saver_active());
    a
}

#[test]
fn any_key_or_click_wakes_the_screensaver_and_nothing_else_happens() {
    for way in WAYS {
        let mut a = idle_home();
        back(&mut a, way);
        assert!(!a.saver_active(), "{way:?}");
        assert_eq!(a.screen_name(), "home", "{way:?}");
    }
    let mut a = idle_home();
    click(
        &mut a,
        glass_bench_core::input::Point { x: 300.0, y: 300.0 },
    );
    assert!(!a.saver_active(), "a click wakes it");
}

fn playing() -> App {
    let mut a = home();
    a.press(Key::Down);
    a.settle(0.3);
    a.use_fake_player();
    a.press(Key::Up);
    a.settle(0.3);
    a.press(Key::Select);
    a.settle(0.5);
    assert!(a.playing.is_some());
    a
}

#[test]
fn the_player_menus_and_info_panel_close_with_the_first_back() {
    use tv_app::overlay::{Focus, Menu};
    for way in WAYS {
        for menu in [Menu::Audio, Menu::Subtitles, Menu::Stats] {
            let mut a = playing();
            a.press(Key::Up);
            a.controls.overlay.focus = Focus::Menu(menu, 0);
            back(&mut a, way);
            assert!(
                !matches!(a.controls.overlay.focus, Focus::Menu(..)),
                "{menu:?} {way:?}"
            );
            assert!(
                a.playing.is_some(),
                "the first back only closes the menu {menu:?} {way:?}"
            );
            assert!(
                back_until(&mut a, way, 6, |a| a.playing.is_none()),
                "{menu:?} {way:?}"
            );
        }
    }
}

#[test]
fn details_from_every_tab_goes_back_on_the_first_press_after_a_hover_with_the_season_rail_far_down()
{
    for way in WAYS {
        for tab in [Destination::Home, Destination::Library, Destination::Search] {
            let mut a = App::stress();
            a.wait_loaded();
            a.open_tab(tab.index());
            a.wait_loaded();
            a.settle(0.5);
            let id = tv_app::scenes::find(&a, tv_app::scenes::MANY_SEASONS).unwrap();
            a.open_details(&id);
            a.settle(1.0);
            assert_eq!(a.details_open(), 1);
            for _ in 0..40 {
                a.press(Key::Down);
            }
            for _ in 0..12 {
                a.press(Key::Right);
            }
            a.settle(0.5);
            a.input(Event::PointerMoved(glass_bench_core::input::Point {
                x: 700.0,
                y: 500.0,
            }));
            a.settle(0.3);
            back(&mut a, way);
            a.settle(1.0);
            assert_eq!(a.details_open(), 0, "{tab:?} {way:?}");
        }
    }
}

struct IdleTuner;

impl tv_providers::tuner::TunerBackend for IdleTuner {
    fn kind(&self) -> &'static str {
        "fake"
    }
    fn describe(
        &self,
    ) -> Result<tv_providers::tuner::FrontendCaps, tv_providers::tuner::TunerError> {
        Ok(tv_providers::tuner::FrontendCaps {
            systems: vec![(tv_providers::tuner::System::DvbS2, 1)],
        })
    }
    fn open(
        &self,
        _: &tv_providers::tuner::Tune,
        _: &[u16],
    ) -> Result<Box<dyn tv_providers::tuner::TsStream>, tv_providers::tuner::TunerError> {
        Err(tv_providers::tuner::TunerError::Busy)
    }
    fn stream_url(&self, _: &tv_providers::tuner::Tune, _: &[u16]) -> String {
        "http://127.0.0.1:1/".into()
    }
    fn frontends(
        &self,
    ) -> Result<Vec<tv_providers::tuner::status::FrontendStatus>, tv_providers::tuner::TunerError>
    {
        Ok(Vec::new())
    }
}

fn tuner_app() -> App {
    let dir = std::env::temp_dir().join(format!("tvb-back-tuner-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    tv_providers::tuner::book::set_dir(Some(dir));
    let mut r = tv_core::registry::Registry::new();
    let entry = tv_core::registry::ProviderEntry {
        id: "sat".into(),
        kind: "tuner".into(),
        enabled: true,
        name: Some("Dish".into()),
        url: None,
        path: None,
        credentials: None,
        options: Default::default(),
    };
    r.add_instance(
        entry,
        Arc::new(tv_providers::tuner::provider::Tuner::new(
            "sat",
            "Dish",
            Arc::new(IdleTuner),
        )),
    );
    let mut a = App::with_data(tv_app::data::Data::new(r));
    a.wait_loaded();
    a.settle(0.5);
    a
}

#[test]
fn back_from_the_settings_channels_jump_returns_to_the_settings_row_by_every_route() {
    use tv_app::view_settings::Pref;
    for way in WAYS {
        let mut a = tuner_app();
        a.open_tab(Destination::Settings.index());
        a.settle(0.5);
        a.go_to_settings_row(Pref::LiveTv);
        assert_eq!(
            a.settings_view().unwrap().focused_pref(),
            Some(Pref::LiveTv),
            "{way:?} starts on the row"
        );
        a.press(Key::Select);
        a.settle(0.5);
        assert_eq!(a.screen_name(), "live", "{way:?} jumped");
        back(&mut a, way);
        assert_eq!(
            a.screen_name(),
            "settings",
            "{way:?} lands on {}",
            a.input_state()
        );
        assert_eq!(
            a.settings_view().unwrap().focused_pref(),
            Some(Pref::LiveTv),
            "{way:?}"
        );
        assert!(!a.menu_has_focus(), "{way:?}");
    }
}

#[test]
fn back_after_a_menu_tab_change_does_not_return_to_the_jump_origin() {
    use tv_app::view_settings::Pref;
    let mut a = tuner_app();
    a.open_tab(Destination::Settings.index());
    a.settle(0.5);
    a.go_to_settings_row(Pref::LiveTv);
    a.press(Key::Select);
    a.settle(0.5);
    a.open_tab(Destination::Movies.index());
    a.settle(0.5);
    back(&mut a, Way::Key);
    back(&mut a, Way::Key);
    assert_eq!(a.screen_name(), "home");
}

#[test]
fn the_player_stops_within_two_backs_from_every_overlay_state() {
    use tv_app::overlay::{Focus, Menu};
    let states: Vec<(&str, Focus)> = vec![
        ("hidden", Focus::Hidden),
        ("bar", Focus::Bar(0)),
        ("seek", Focus::Seek),
        ("audio", Focus::Menu(Menu::Audio, 0)),
        ("subtitles", Focus::Menu(Menu::Subtitles, 0)),
        ("stats", Focus::Menu(Menu::Stats, 0)),
        ("info", Focus::Menu(Menu::Info, 0)),
        ("tabs", Focus::Tabs(Menu::Stats)),
    ];
    for way in WAYS {
        for (name, focus) in &states {
            let mut a = playing();
            a.press(Key::Up);
            a.controls.overlay.focus = focus.clone();
            let mut presses = 0;
            while a.playing.is_some() && presses < 6 {
                back(&mut a, way);
                presses += 1;
            }
            assert!(a.playing.is_none(), "{name} {way:?} never stopped");
            assert!(presses <= 2, "{name} {way:?} took {presses} backs");
        }
    }
}

#[test]
fn back_from_a_built_in_source_app_opened_from_home_returns_to_home_by_every_route() {
    for way in WAYS {
        let mut a = home();
        let col = a
            .catalogue
            .entries()
            .iter()
            .position(|e| e.id == "jellyfin")
            .unwrap();
        for _ in 0..30 {
            a.press(Key::Down);
            a.settle(0.1);
        }
        for _ in 0..col {
            a.press(Key::Right);
            a.settle(0.1);
        }
        a.press(Key::Select);
        a.settle(0.5);
        assert_eq!(a.screen_name(), "settings", "{way:?} jumped");
        back(&mut a, way);
        a.wait_loaded();
        a.settle(1.0);
        assert_eq!(
            a.screen_name(),
            "home",
            "{way:?} lands on {}",
            a.input_state()
        );
        assert!(!a.menu_has_focus(), "{way:?}");
    }
}
