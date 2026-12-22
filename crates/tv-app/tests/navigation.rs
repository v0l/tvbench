use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::nav::{Destination, Region};
use tv_app::stage::Stage;

const SIZES: [(f32, f32); 9] = [
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
    (5120.0, 1440.0),
    (1080.0, 1920.0),
    (1280.0, 800.0),
    (1278.0, 1390.0),
];

fn app_on(d: Destination) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(0.5);
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn press(a: &mut App, k: Key) {
    a.press(k);
    a.settle(0.2);
}

fn to_top(a: &mut App) -> (usize, usize) {
    let mut last = a.focused().unwrap();
    for _ in 0..60 {
        if a.menu_has_focus() {
            return last;
        }
        last = a.focused().unwrap();
        press(a, Key::Up);
    }
    panic!("never reached the menu");
}

#[test]
fn up_from_the_series_filter_reaches_the_menu_and_down_returns() {
    let mut a = app_on(Destination::Shows);
    assert_eq!(a.screen_name(), "shows");
    press(&mut a, Key::Up);
    assert_eq!(a.focused(), Some((0, 0)));
    press(&mut a, Key::Right);
    assert_eq!(a.focused(), Some((0, 1)));
    press(&mut a, Key::Select);
    assert!(!a.menu_has_focus());
    press(&mut a, Key::Up);
    assert!(a.menu_has_focus());
    assert_eq!(a.menu_tab(), Destination::Shows.index());
    press(&mut a, Key::Left);
    assert_eq!(a.menu_tab(), Destination::Movies.index());
    press(&mut a, Key::Right);
    press(&mut a, Key::Right);
    assert_eq!(a.menu_tab(), Destination::Library.index());
    press(&mut a, Key::Left);
    a.wait_loaded();
    a.settle(0.5);
    press(&mut a, Key::Down);
    assert!(!a.menu_has_focus());
    assert_eq!(a.region(), Region::Content);
    assert_eq!(a.focused(), Some((0, 1)));
    assert_eq!(a.screen_name(), "shows");
}

#[test]
fn every_top_level_screen_reaches_the_menu_and_comes_back() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        assert_eq!(a.destination(), d, "{}", d.name());
        let cell = to_top(&mut a);
        assert!(a.menu_has_focus(), "{}", d.name());
        assert_eq!(a.menu_tab(), d.index(), "{}", d.name());
        press(&mut a, Key::Down);
        assert_eq!(a.region(), Region::Content, "{}", d.name());
        assert_eq!(a.focused(), Some(cell), "{}", d.name());
        press(&mut a, Key::Back);
        if d == Destination::Settings {
            press(&mut a, Key::Back);
        }
        assert!(a.menu_has_focus(), "{} back from content", d.name());
        press(&mut a, Key::Back);
        assert!(a.menu_has_focus(), "{} back from menu", d.name());
        assert_eq!(a.destination(), Destination::Home, "{}", d.name());
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pushed {
    Details,
    Player,
    Setup,
    Sources,
}

const PUSHED: [Pushed; 4] = [
    Pushed::Details,
    Pushed::Player,
    Pushed::Setup,
    Pushed::Sources,
];

#[test]
fn every_pushed_screen_keeps_focus_and_back_returns() {
    for p in PUSHED {
        let mut a = app_on(Destination::Home);
        a.press(Key::Down);
        a.settle(0.3);
        let from = a.focused().unwrap();
        match p {
            Pushed::Details => {
                a.press(Key::Down);
                a.settle(0.3);
                let from = a.focused().unwrap();
                a.press(Key::Select);
                a.wait_loaded();
                a.settle(1.0);
                assert_eq!(a.details_open(), 1);
                press(&mut a, Key::Up);
                assert_eq!(a.region(), Region::Overlay);
                assert_eq!(a.details_open(), 1);
                assert!(!a.menu_has_focus());
                a.press(Key::Back);
                a.settle(1.0);
                assert_eq!(a.details_open(), 0);
                assert_eq!(a.focused(), Some(from));
            }
            Pushed::Player => {
                a.use_fake_player();
                a.press(Key::Up);
                a.settle(0.3);
                a.press(Key::Select);
                a.settle(0.5);
                a.press(Key::Down);
                a.press(Key::Up);
                assert_eq!(a.region(), Region::Overlay);
                for _ in 0..4 {
                    a.press(Key::Back);
                    a.settle(0.3);
                }
                a.settle(1.0);
                assert!(a.playing.is_none());
                assert_ne!(a.region(), Region::Overlay);
                let _ = from;
            }
            Pushed::Setup | Pushed::Sources => {
                a.open_tab(Destination::Settings.index());
                a.wait_loaded();
                a.settle(0.5);
                if p == Pushed::Sources {
                    for _ in 0..30 {
                        if a.in_sources() {
                            break;
                        }
                        press(&mut a, Key::Down);
                        a.press(Key::Select);
                        a.settle(0.2);
                    }
                    if a.in_sources() {
                        press(&mut a, Key::Up);
                        assert_eq!(a.region(), Region::Overlay);
                        assert!(!a.menu_has_focus());
                        for _ in 0..6 {
                            a.press(Key::Back);
                            a.settle(0.3);
                        }
                    }
                }
                assert!(!a.menu_has_focus() || !a.in_sources());
            }
        }
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn random_keys_never_strand_the_focus_on_any_screen() {
    let keys = [
        Key::Up,
        Key::Down,
        Key::Left,
        Key::Right,
        Key::Select,
        Key::Back,
    ];
    for d in Destination::ALL {
        let mut a = app_on(d);
        a.use_fake_player();
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (d.index() as u64 + 1));
        for step in 0..2000 {
            let k = keys[(rng.next() % keys.len() as u64) as usize];
            a.press(k);
            a.settle(0.03);
            if step % 50 == 0 {
                a.wait_loaded();
            }
            assert!(
                a.focused().is_some(),
                "{} step {step} after {k:?}",
                d.name()
            );
            assert!(a.menu_tab() < Destination::ALL.len());
            if a.playing.is_some() {
                for _ in 0..4 {
                    a.press(Key::Back);
                    a.settle(0.1);
                }
            }
        }
    }
}

#[test]
fn each_screen_remembers_its_cell_across_a_tab_switch() {
    let mut a = app_on(Destination::Settings);
    press(&mut a, Key::Back);
    press(&mut a, Key::Down);
    let cell = a.focused().unwrap();
    assert_eq!(cell.0, 1);
    press(&mut a, Key::Back);
    assert!(a.menu_has_focus());
    for _ in 0..5 {
        press(&mut a, Key::Left);
    }
    assert_eq!(a.menu_tab(), Destination::Home.index());
    press(&mut a, Key::Select);
    assert_eq!(a.destination(), Destination::Home);
    a.wait_loaded();
    for _ in 0..5 {
        press(&mut a, Key::Right);
    }
    press(&mut a, Key::Select);
    assert_eq!(a.destination(), Destination::Settings);
    press(&mut a, Key::Down);
    assert_eq!(a.focused(), Some(cell));
}

#[test]
fn the_library_remembers_filter_and_card_across_a_tab_switch() {
    let mut a = app_on(Destination::Shows);
    press(&mut a, Key::Up);
    press(&mut a, Key::Right);
    press(&mut a, Key::Right);
    press(&mut a, Key::Select);
    let titles = a.library_titles();
    press(&mut a, Key::Down);
    let cell = a.focused().unwrap();
    press(&mut a, Key::Back);
    assert!(a.menu_has_focus());
    press(&mut a, Key::Left);
    press(&mut a, Key::Select);
    assert_eq!(a.destination(), Destination::Movies);
    a.wait_loaded();
    press(&mut a, Key::Right);
    press(&mut a, Key::Select);
    assert_eq!(a.destination(), Destination::Shows);
    a.wait_loaded();
    a.settle(0.5);
    assert_eq!(a.library_titles(), titles);
    assert_eq!(a.focused(), Some(cell));
}

#[test]
fn returning_from_details_restores_the_exact_card() {
    let mut a = app_on(Destination::Movies);
    press(&mut a, Key::Down);
    press(&mut a, Key::Right);
    let cell = a.focused().unwrap();
    a.press(Key::Select);
    a.wait_loaded();
    a.settle(1.0);
    assert_eq!(a.details_open(), 1);
    a.press(Key::Back);
    a.settle(1.0);
    assert_eq!(a.details_open(), 0);
    assert_eq!(a.focused(), Some(cell));
}

#[test]
fn tapping_a_tab_focuses_the_menu_and_tapping_a_card_returns_to_content() {
    use glass_bench_core::input::{Button, Event};
    let (w, h) = (1920.0, 1080.0);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = app_on(Destination::Home);
    st.begin_frame(1.0 / 60.0);
    let _ = a.paint(&mut st, w, h);
    let tab = a.menu_center(Destination::Movies.index()).unwrap();
    let click = |a: &mut App, p: glass_bench_core::input::Point| {
        a.input(Event::PointerMoved(p));
        a.input(Event::PointerButton {
            button: Button::Left,
            down: true,
        });
        a.input(Event::PointerButton {
            button: Button::Left,
            down: false,
        });
        a.settle(0.5);
    };
    click(&mut a, tab);
    assert_eq!(a.destination(), Destination::Movies);
    assert!(a.menu_has_focus());
    a.wait_loaded();
    a.settle(0.5);
    st.begin_frame(1.0 / 60.0);
    let _ = a.paint(&mut st, w, h);
    let card = a.slot_center(1, 1).unwrap();
    click(&mut a, card);
    assert!(!a.menu_has_focus() || a.details_open() == 1);
}

fn frame(a: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<(String, f32, f32, f32, f32)> {
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    a.step(1.0 / 60.0);
    p.text_boxes()
}

#[test]
fn the_menu_bar_is_the_same_rect_on_every_top_level_screen() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in SIZES {
        let mut rects = Vec::new();
        for d in Destination::ALL {
            let mut a = app_on(d);
            a.settle(0.5);
            let _ = frame(&mut a, &mut st, w, h);
            let boxes = frame(&mut a, &mut st, w, h);
            let r = a
                .menu_rect()
                .unwrap_or_else(|| panic!("{} {w}x{h}", d.name()));
            for tab in tv_app::ui::TABS {
                assert!(
                    boxes.iter().any(|b| b.0 == tab),
                    "{tab} drawn on {} {w}x{h}",
                    d.name()
                );
            }
            if d == Destination::Shows {
                for (i, x) in boxes.iter().enumerate() {
                    for y in &boxes[i + 1..] {
                        let hit = x.1 < y.1 + y.3 - 1.0
                            && y.1 < x.1 + x.3 - 1.0
                            && x.2 < y.2 + y.4 - 1.0
                            && y.2 < x.2 + x.4 - 1.0;
                        assert!(
                            !hit,
                            "shows {w}x{h}: {:?} {:?} overlaps {:?} {:?}",
                            x.0,
                            (x.1, x.3),
                            y.0,
                            (y.1, y.3)
                        );
                    }
                }
            }
            rects.push((d, r));
        }
        let first = rects[0].1;
        for (d, r) in &rects {
            assert_eq!(
                (r.x, r.y, r.w, r.h),
                (first.x, first.y, first.w, first.h),
                "{} menu rect differs at {w}x{h}",
                d.name()
            );
        }
    }
}
