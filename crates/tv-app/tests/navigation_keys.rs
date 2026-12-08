use tv_app::app::App;
use tv_app::nav::{Destination, PUSHED, Pushed, Region};
use tv_core::input::{Device, Event, KeyName, Mods, Point};

fn app_on(d: Destination) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(0.5);
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn key(a: &mut App, k: KeyName) {
    for down in [true, false] {
        a.input(Event::Key {
            key: k,
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
    a.settle(0.2);
}

fn open_sources(a: &mut App) {
    a.open_tab(Destination::Settings.index());
    a.wait_loaded();
    for _ in 0..60 {
        if a.in_sources() {
            return;
        }
        key(a, KeyName::Down);
        key(a, KeyName::Enter);
    }
}

fn up_to_menu(a: &mut App) -> (usize, usize) {
    let mut last = a.focused().unwrap();
    for _ in 0..80 {
        if a.menu_has_focus() {
            return last;
        }
        last = a.focused().unwrap();
        key(a, KeyName::Up);
    }
    panic!("never reached the menu on {}", a.screen_name());
}

#[test]
fn up_reaches_the_menu_on_every_screen_through_keyboard_events() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        assert_eq!(a.screen_name(), d.name());
        let cell = up_to_menu(&mut a);
        assert_eq!(a.menu_tab(), d.index(), "{}", d.name());
        key(&mut a, KeyName::Down);
        assert_eq!(a.region(), Region::Content, "{}", d.name());
        assert_eq!(a.focused(), Some(cell), "{}", d.name());
    }
}

#[test]
fn up_reaches_the_menu_after_walking_to_the_last_row() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        for _ in 0..80 {
            key(&mut a, KeyName::Down);
        }
        assert_eq!(a.region(), Region::Content, "{}", d.name());
        up_to_menu(&mut a);
        assert!(a.menu_has_focus(), "{}", d.name());
    }
}

#[test]
fn up_reaches_the_menu_after_leaving_each_overlay_with_escape() {
    for d in Destination::ALL {
        for open in [Pushed::Sources, Pushed::Setup] {
            let mut a = app_on(d);
            match open {
                Pushed::Sources => {
                    open_sources(&mut a);
                    assert!(a.in_sources());
                }
                _ => {
                    a.open_network();
                    assert!(a.network().is_some());
                }
            }
            for _ in 0..8 {
                key(&mut a, KeyName::Escape);
            }
            assert!(a.network().is_none() && !a.in_sources());
            up_to_menu(&mut a);
            assert!(a.menu_has_focus(), "{} after {open:?}", d.name());
        }
    }
}

#[test]
fn a_hidden_pointer_does_not_hold_focus_in_the_content() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        a.input(Event::PointerMoved(Point { x: 400.0, y: 400.0 }));
        a.settle(1.0);
        key(&mut a, KeyName::Down);
        assert_eq!(a.device(), Device::Keyboard, "{}", d.name());
        up_to_menu(&mut a);
        a.settle(2.0);
        assert!(a.menu_has_focus(), "{} pointer pulled focus back", d.name());
    }
}

#[test]
fn up_arrow_from_a_device_node_reaches_the_menu_on_every_screen() {
    let mut dec = tv_core::remote::EvdevDecoder::new();
    for d in Destination::ALL {
        let mut a = app_on(d);
        for _ in 0..80 {
            if a.menu_has_focus() {
                break;
            }
            for value in [1, 0] {
                for ev in dec.feed(1, 103, value) {
                    a.input(ev);
                }
            }
            a.settle(0.2);
        }
        assert!(a.menu_has_focus(), "{}", d.name());
        for value in [1, 0] {
            for ev in dec.feed(1, 108, value) {
                a.input(ev);
            }
        }
        a.settle(0.2);
        assert_eq!(a.region(), Region::Content, "{}", d.name());
    }
}

#[test]
fn every_pushed_screen_is_listed_here() {
    for p in PUSHED {
        match p {
            Pushed::Details | Pushed::Player | Pushed::Setup | Pushed::Sources => {}
        }
    }
    assert_eq!(Destination::ALL.len(), tv_app::ui::TABS.len());
    let mut names: Vec<_> = Destination::ALL.iter().map(|d| d.name()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), Destination::ALL.len());
}
