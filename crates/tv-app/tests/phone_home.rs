#[path = "common/phone.rs"]
mod phone;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::Device;
use glass_bench_core::scale::MIN_TOUCH_DP;
use phone::{PHONES, Phone};
use tv_app::view_home::{Cell, Filter};

fn targets(p: &Phone) -> Vec<(Cell, Rect)> {
    p.app
        .phone_home()
        .expect("the phone home")
        .phone_targets()
        .to_vec()
}

fn rect(p: &Phone, cell: Cell) -> Rect {
    targets(p)
        .into_iter()
        .find(|(c, _)| *c == cell)
        .unwrap_or_else(|| panic!("no {cell:?} on screen"))
        .1
}

fn tap(p: &mut Phone, cell: Cell) {
    let r = rect(p, cell);
    p.tap_rect(r);
}

fn filter(p: &Phone) -> Filter {
    p.app.phone_home().unwrap().phone_filter().unwrap()
}

#[test]
fn every_phone_target_is_touch_sized_inside_the_safe_area() {
    for (w, h, density, safe) in PHONES {
        let p = Phone::new(w, h, density, safe);
        let (dw, dh) = (w / density, h / density);
        let targets = targets(&p);
        for want in [Cell::Settings, Cell::Search, Cell::Filter(Filter::Live)] {
            assert!(targets.iter().any(|(c, _)| *c == want), "{w}x{h} {want:?}");
        }
        for (cell, r) in &targets {
            assert!(
                r.w >= MIN_TOUCH_DP && r.h >= MIN_TOUCH_DP,
                "{w}x{h} {cell:?}: {r:?} is under {MIN_TOUCH_DP} dp"
            );
            assert!(
                r.x >= safe[0] - 0.5 && r.right() <= dw - safe[2] + 0.5,
                "{w}x{h} {cell:?}: {r:?} crosses a side inset"
            );
        }
        assert!(rect(&p, Cell::Search).y >= safe[1], "{w}x{h}");
        assert!(rect(&p, Cell::Settings).y >= safe[1], "{w}x{h}");
        assert!(dh > safe[1] + safe[3]);
    }
}

#[test]
fn a_tv_sized_window_keeps_the_tv_home() {
    for (w, h, density) in [
        (1280.0, 800.0, 1.0),
        (1920.0, 1080.0, 1.0),
        (1920.0, 1080.0, 2.0),
        (3840.0, 2160.0, 1.0),
    ] {
        let p = Phone::new(w, h, density, [0.0; 4]);
        assert!(p.app.phone_home().is_none(), "{w}x{h} at {density}");
        assert!(p.app.menu_rect().is_some(), "{w}x{h}: the top bar");
    }
}

#[test]
fn a_tap_on_a_chip_filters_and_a_tap_on_a_poster_opens_details() {
    for (w, h, density, safe) in [PHONES[0], PHONES[2]] {
        let mut p = Phone::new(w, h, density, safe);
        tap(&mut p, Cell::Filter(Filter::Movies));
        assert_eq!(filter(&p), Filter::Movies);
        assert_eq!(p.app.device(), Device::Touch);
        let poster = targets(&p)
            .into_iter()
            .map(|(c, _)| c)
            .find(|c| matches!(c, Cell::Item(..)))
            .expect("a movie poster");
        tap(&mut p, poster);
        assert_eq!(p.app.details_open(), 1, "{w}x{h}");
        p.app.press(Key::Back);
        p.frames(30);
        assert_eq!(p.app.details_open(), 0, "{w}x{h}");
        assert_eq!(filter(&p), Filter::Movies, "{w}x{h}");
    }
}

#[test]
fn resume_starts_playback() {
    let mut p = Phone::new(390.0, 844.0, 1.0, [0.0; 4]);
    tap(&mut p, Cell::Resume);
    assert!(p.app.playing.is_some());
}

#[test]
fn every_section_is_reachable_by_touch_and_back_returns_home() {
    for (cell, screen) in [
        (Cell::Settings, "settings"),
        (Cell::Search, "search"),
        (Cell::Filter(Filter::Live), "live"),
        (Cell::LibraryAll, "library"),
    ] {
        let mut p = Phone::new(390.0, 844.0, 1.0, [0.0; 4]);
        tap(&mut p, cell);
        assert_eq!(p.app.screen_name(), screen);
        p.app.back_pressed();
        p.frames(3);
        for _ in 0..3 {
            if p.app.screen_name() == "home" {
                break;
            }
            p.app.back_pressed();
            p.frames(3);
        }
        assert_eq!(p.app.screen_name(), "home", "back from {screen}");
    }
}

#[test]
fn a_drag_scrolls_the_page() {
    let mut p = Phone::new(390.0, 844.0, 1.0, [0.0; 4]);
    let chips = rect(&p, Cell::Filter(Filter::All));
    p.drag((200.0, 700.0), (200.0, 300.0));
    p.frames(30);
    assert!(rect(&p, Cell::Filter(Filter::All)).y < chips.y - 200.0);
    assert_eq!(p.app.details_open(), 0);
}

#[test]
fn keys_keep_the_focused_phone_row_on_the_anchor_line() {
    for (w, h) in [(390.0, 844.0), (844.0, 390.0)] {
        let mut p = Phone::new(w, h, 1.0, [0.0; 4]);
        let tall = tv_app::layout::Layout::new(w, h, 0).h;
        let mut centres = Vec::new();
        for _ in 0..8 {
            p.app.press(Key::Down);
            p.frames(20);
            let (row, col) = p.app.focused().unwrap();
            let r = p
                .app
                .slot_rect(row, col)
                .expect("the focused cell is drawn");
            centres.push(r.center().1 / tall);
        }
        let anchor = tv_core::scroll::ANCHOR;
        for c in &centres[4..] {
            assert!((c - anchor).abs() < 0.03, "{w}x{h}: {centres:?}");
        }
    }
}

#[test]
fn keys_walk_the_phone_home_and_open_what_is_focused() {
    let mut p = Phone::new(390.0, 844.0, 1.0, [0.0; 4]);
    p.app.press(Key::Down);
    p.frames(3);
    p.app.press(Key::Down);
    p.frames(3);
    p.app.press(Key::Select);
    p.frames(3);
    assert_eq!(p.app.details_open(), 1);
}
