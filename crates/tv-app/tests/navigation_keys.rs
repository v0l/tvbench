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
fn every_settings_row_reaches_the_menu_with_up_and_select_then_escape_keeps_it_reachable() {
    let rows = {
        let a = app_on(Destination::Settings);
        a.settings_rows()
    };
    assert!(rows > 10);
    for row in 0..rows {
        let mut a = app_on(Destination::Settings);
        for _ in 0..row {
            key(&mut a, KeyName::Down);
        }
        assert_eq!(a.focused().map(|f| f.0), Some(row), "row {row}");
        up_to_menu(&mut a);
        assert!(a.menu_has_focus(), "row {row}");
        key(&mut a, KeyName::Down);
        for _ in 0..row {
            key(&mut a, KeyName::Down);
        }
        key(&mut a, KeyName::Enter);
        for _ in 0..6 {
            key(&mut a, KeyName::Escape);
            if a.destination() != Destination::Settings {
                a.open_tab(Destination::Settings.index());
            }
        }
        up_to_menu(&mut a);
        assert!(a.menu_has_focus(), "row {row} after select");
    }
}

#[test]
fn a_one_pixel_mouse_twitch_between_arrow_keys_does_not_take_focus_off_the_menu() {
    use std::sync::Arc;
    use tv_app::stage::Stage;
    let (w, h) = (1920.0, 1080.0);
    let mut st = Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap())).unwrap();
    for d in Destination::ALL {
        let mut a = app_on(d);
        for _ in 0..3 {
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
            a.step(1.0 / 60.0);
        }
        let at = Point { x: 700.0, y: 500.0 };
        a.input(Event::PointerMoved(at));
        a.settle(0.3);
        let twitch = |a: &mut App, n: f32| {
            a.input(Event::PointerMoved(Point {
                x: at.x + n,
                y: at.y,
            }));
            a.settle(0.05);
        };
        up_to_menu(&mut a);
        twitch(&mut a, 1.0);
        assert!(a.menu_has_focus(), "{} twitch after up", d.name());
        key(&mut a, KeyName::Down);
        twitch(&mut a, -1.0);
        assert_eq!(a.region(), Region::Content, "{} down", d.name());
        key(&mut a, KeyName::Up);
        twitch(&mut a, 2.0);
        assert_eq!(a.device(), Device::Keyboard, "{}", d.name());
    }
}

#[test]
fn real_keyboard_and_cec_sequences_with_syn_and_autorepeat_reach_the_menu() {
    use tv_core::remote::{EV_KEY, EvdevDecoder, cec_event};
    let syn = |a: &mut App, dec: &mut EvdevDecoder| {
        for ev in dec.feed(0, 0, 0) {
            a.input(ev);
        }
    };
    for d in Destination::ALL {
        let mut a = app_on(d);
        let mut dec = EvdevDecoder::new();
        for code in [108u16, 108, 108] {
            for value in [1, 2, 2, 0] {
                for ev in dec.feed(EV_KEY, code, value) {
                    a.input(ev);
                }
                syn(&mut a, &mut dec);
            }
            a.settle(0.2);
        }
        for _ in 0..80 {
            if a.menu_has_focus() {
                break;
            }
            for value in [1, 2, 0] {
                for ev in dec.feed(EV_KEY, 103, value) {
                    a.input(ev);
                }
                syn(&mut a, &mut dec);
            }
            a.settle(0.2);
        }
        assert!(a.menu_has_focus(), "evdev {}", d.name());
        for down in [true, false] {
            a.input(cec_event(0x02, down).unwrap());
        }
        a.settle(0.2);
        assert_eq!(a.region(), Region::Content, "cec down {}", d.name());
        for _ in 0..80 {
            if a.menu_has_focus() {
                break;
            }
            for down in [true, false] {
                a.input(cec_event(0x01, down).unwrap());
            }
            a.settle(0.2);
        }
        assert!(a.menu_has_focus(), "cec {}", d.name());
    }
}

#[test]
fn an_idle_mouse_sending_lone_small_moves_for_a_minute_never_takes_the_menu() {
    let gaps = [6.3f32, 2.0, 2.0, 17.2, 4.5, 12.8, 3.0, 9.0];
    for d in Destination::ALL {
        let mut a = app_on(d);
        let at = Point { x: 900.0, y: 600.0 };
        a.input(Event::PointerMoved(at));
        a.settle(0.3);
        up_to_menu(&mut a);
        let (mut t, mut i, mut x) = (0.0f32, 0usize, at.x);
        while t < 60.0 {
            let gap = gaps[i % gaps.len()];
            a.settle(gap);
            t += gap;
            i += 1;
            x += 1.0;
            a.input(Event::PointerMoved(Point { x, y: at.y }));
            a.settle(0.05);
            assert!(a.menu_has_focus(), "{} at {t}s", d.name());
            key(&mut a, KeyName::Down);
            assert_eq!(a.region(), Region::Content, "{} down at {t}s", d.name());
            key(&mut a, KeyName::Up);
            up_to_menu(&mut a);
        }
    }
}

#[test]
fn real_mouse_use_still_takes_pointer_mode() {
    let mut a = app_on(Destination::Home);
    key(&mut a, KeyName::Down);
    let at = Point { x: 500.0, y: 500.0 };
    a.input(Event::PointerMoved(at));
    for i in 1..=4 {
        a.input(Event::PointerMoved(Point {
            x: at.x + i as f32,
            y: at.y,
        }));
    }
    assert_eq!(a.device(), Device::Pointer);
    key(&mut a, KeyName::Down);
    a.input(Event::PointerMoved(Point { x: 520.0, y: 500.0 }));
    assert_eq!(a.device(), Device::Pointer);
    key(&mut a, KeyName::Down);
    a.input(Event::Wheel {
        dx: 0.0,
        dy: 1.0,
        lines: true,
        mods: Mods::default(),
    });
    assert_eq!(a.device(), Device::Pointer);
    key(&mut a, KeyName::Down);
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: tv_core::input::Button::Left,
            down,
        });
    }
    assert_eq!(a.device(), Device::Pointer);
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
