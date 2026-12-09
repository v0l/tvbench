use std::sync::Arc;

use tv_app::app::App;
use tv_app::nav::{Destination, Pushed};
use tv_core::focus::Key;
use tv_core::input::{Button, Event};
use tv_core::netfake::FakeBackend;
use tv_core::sources::Book;
use tv_core::registry::MemoryCredentials;

#[derive(Clone, Copy, Debug)]
enum Way {
    Key,
    Pointer,
}

const WAYS: [Way; 2] = [Way::Key, Way::Pointer];

fn back(a: &mut App, way: Way) {
    match way {
        Way::Key => a.press(Key::Back),
        Way::Pointer => {
            a.input(Event::PointerMoved(tv_core::input::Point { x: 400.0, y: 300.0 }));
            a.input(Event::PointerButton {
                button: Button::Right,
                down: true,
            });
            a.input(Event::PointerButton {
                button: Button::Right,
                down: false,
            });
        }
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

fn click(a: &mut App, p: tv_core::input::Point) {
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

fn centre_of(a: &App) -> tv_core::input::Point {
    let r = a.back_control_rect().expect("a visible back control");
    let lay = a.env.layout;
    tv_core::input::Point {
        x: (r.x + r.w * 0.5) * lay.scale,
        y: (r.y + r.h * 0.5) * lay.scale,
    }
}

#[test]
fn the_pushed_views_show_a_back_control_to_the_pointer_and_clicking_it_leaves() {
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut a = home();
        a.env.net_backend = Arc::new(FakeBackend::pi());
        a.input(Event::PointerMoved(tv_core::input::Point { x: 300.0, y: 300.0 }));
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
        a.input(Event::PointerMoved(tv_core::input::Point { x: 310.0, y: 310.0 }));
        paint_at(&mut a, w, h);
        assert_eq!(a.details_open(), 1);
        let p = centre_of(&a);
        click(&mut a, p);
        a.settle(1.0);
        assert_eq!(a.details_open(), 0, "details {w}x{h}");
    }
}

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
        assert!(back_until(&mut a, way, 12, |a| a.network().is_none()), "{way:?}");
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
        assert!(back_until(&mut a, way, 4, |a| a.menu_has_focus()), "{way:?}");
    }
}

#[test]
fn the_back_control_writes_stills() {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    let mut st = tv_app::stage::Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap())).unwrap();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut a = home();
        a.env.net_backend = Arc::new(FakeBackend::pi());
        a.input(Event::PointerMoved(tv_core::input::Point { x: 300.0, y: 300.0 }));
        a.open_network();
        a.settle(1.0);
        for _ in 0..4 {
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
            a.step(1.0 / 60.0);
        }
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("back_network_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[test]
fn every_pushed_view_in_the_registry_has_a_back_check() {
    let src = include_str!("back_navigation.rs");
    for p in tv_app::nav::PUSHED {
        let covered = match p {
            Pushed::Details => "the_details_view_goes_back_by_key_and_pointer",
            Pushed::Player => "the_player_goes_back_by_key_and_pointer",
            Pushed::Setup => "the_network_view_goes_back_by_key_and_pointer",
            Pushed::Sources => "the_source_editor_goes_back_by_key_and_pointer",
        };
        assert!(src.contains(&format!("fn {covered}")), "{p:?}");
    }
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
        assert!(back_until(&mut a, way, 3, |a| a.details_open() == 0), "{way:?}");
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
        assert!(back_until(&mut a, way, 6, |a| a.playing.is_none()), "{way:?}");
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

#[test]
fn the_network_view_goes_back_by_key_and_pointer() {
    for way in WAYS {
        let mut a = home();
        a.env.net_backend = Arc::new(FakeBackend::pi());
        a.open_network();
        a.settle(1.0);
        assert!(a.network().is_some(), "{way:?}");
        assert!(back_until(&mut a, way, 6, |a| a.network().is_none()), "{way:?}");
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
