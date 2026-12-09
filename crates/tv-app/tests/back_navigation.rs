use std::sync::Arc;

use tv_app::app::App;
use tv_app::nav::Destination;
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
