#[path = "common/phone.rs"]
mod phone;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::TouchPhase;
use glass_bench_core::scale::MIN_TOUCH_DP;
use phone::{PHONES, Phone};
use tv_app::nav::Destination;
use tv_app::view_library::Cell;

const PHONE_SIZES: [(f32, f32, f32, [f32; 4]); 4] = [PHONES[0], PHONES[1], PHONES[2], PHONES[3]];

fn open(w: f32, h: f32, density: f32, safe: [f32; 4]) -> Phone {
    let mut p = Phone::new(w, h, density, safe);
    p.app.open_tab(Destination::Library.index());
    p.app.wait_loaded();
    p.frames(12);
    p
}

fn targets(p: &Phone) -> Vec<(Cell, Rect)> {
    p.app
        .phone_library()
        .expect("the phone library")
        .phone_targets()
        .to_vec()
}

fn rect_of(p: &Phone, cell: Cell) -> Rect {
    targets(p)
        .into_iter()
        .find(|(c, _)| *c == cell)
        .unwrap_or_else(|| panic!("no {cell:?} on screen"))
        .1
}

fn cols(p: &Phone) -> usize {
    p.app.phone_library().unwrap().phone_cols().unwrap()
}

fn items(p: &Phone) -> Vec<(Cell, Rect)> {
    targets(p)
        .into_iter()
        .filter(|(c, _)| matches!(c, Cell::Item(..)))
        .collect()
}

#[test]
fn the_library_takes_its_column_count_from_the_width() {
    for (w, h, density, safe) in PHONE_SIZES {
        let p = open(w, h, density, safe);
        let dw = w / density;
        let c = cols(&p);
        let inner = dw - safe[0] - safe[2] - 32.0;
        let want = (((inner + 10.0) / 170.0).floor() as usize).clamp(2, 4);
        assert_eq!(c, want, "{w}x{h}: {c} columns at {dw} dp");
        assert!((2..=4).contains(&c), "{w}x{h}: {c} columns");
        if dw < 500.0 {
            assert_eq!(c, 2, "{w}x{h}: {dw} dp is two columns");
        }
        let row: Vec<Rect> = items(&p)
            .into_iter()
            .filter(|(c, _)| matches!(c, Cell::Item(0, _)))
            .map(|(_, r)| r)
            .collect();
        assert_eq!(row.len(), c, "{w}x{h}: first row has {c} posters");
        for pair in row.windows(2) {
            assert!(pair[0].right() < pair[1].x, "{w}x{h}: posters overlap");
        }
        assert!(
            row[0].w >= 150.0,
            "{w}x{h}: posters only {} dp wide",
            row[0].w
        );
    }
}

#[test]
fn every_phone_library_target_is_touch_sized_inside_the_safe_area() {
    for (w, h, density, safe) in PHONE_SIZES {
        let p = open(w, h, density, safe);
        let (dw, dh) = (w / density, h / density);
        for (cell, r) in targets(&p) {
            assert!(
                r.w >= MIN_TOUCH_DP && r.h >= MIN_TOUCH_DP,
                "{w}x{h} {cell:?}: {r:?} is under {MIN_TOUCH_DP} dp"
            );
            assert!(
                r.x >= safe[0] - 0.5 && r.right() <= dw - safe[2] + 0.5,
                "{w}x{h} {cell:?}: {r:?} crosses a side inset"
            );
        }
        assert!(dh > safe[1] + safe[3]);
    }
}

#[test]
fn a_drag_reaches_the_last_title_and_the_fling_carries_on() {
    for (w, h, density, safe) in PHONE_SIZES {
        let mut p = open(w, h, density, safe);
        let dw = w / density;
        let dh = h / density;
        let first = rect_of(&p, Cell::Item(0, 0));
        p.drag((dw * 0.5, dh * 0.75), (dw * 0.5, dh * 0.4));
        p.frames(1);
        let at_release = rect_of(&p, Cell::Item(0, 0));
        p.frames(30);
        let coasted = rect_of(&p, Cell::Item(0, 0));
        assert!(
            coasted.y < at_release.y - 20.0,
            "{w}x{h}: the fling carried on {at_release:?} -> {coasted:?}"
        );
        assert!(first.y > coasted.y, "{w}x{h}: the grid moved");
        let mut guard = 0;
        while !reaches_last(&p, safe) && guard < 40 {
            p.drag((dw * 0.5, dh * 0.75), (dw * 0.5, dh * 0.2));
            p.frames(30);
            guard += 1;
        }
        assert!(
            reaches_last(&p, safe),
            "{w}x{h}: never reached the last title"
        );
        assert_eq!(p.app.details_open(), 0, "{w}x{h}: a scroll opened details");
    }
}

const TITLE_H: f32 = 12.0 * 1.45 * 2.0 + 6.0;

fn reaches_last(p: &Phone, safe: [f32; 4]) -> bool {
    let view = p.app.phone_library().unwrap();
    let all = view.shown_len();
    let c = cols(p);
    let last_row = (all - 1) / c;
    let Some(&(_, r)) = targets(p)
        .iter()
        .find(|(cell, _)| matches!(cell, Cell::Item(row, _) if *row == last_row))
    else {
        return false;
    };
    r.bottom() + TITLE_H <= p.h / p.density - safe[3] + 0.5
}

#[test]
fn a_tap_on_a_filter_and_a_sort_switches_them_and_a_tap_on_a_poster_opens_details() {
    for (w, h, density, safe) in [PHONE_SIZES[0], PHONE_SIZES[2]] {
        let mut p = open(w, h, density, safe);
        let first = rect_of(&p, Cell::Item(0, 0));
        p.tap_rect(first);
        assert_eq!(p.app.details_open(), 1, "{w}x{h}: tap on a poster");
        p.app.press(Key::Back);
        p.frames(12);
        assert_eq!(p.app.details_open(), 0, "{w}x{h}");
        let sort = rect_of(&p, Cell::Sort(1));
        p.tap_rect(sort);
        let view = p.app.phone_library().unwrap();
        assert_eq!(view.sort_choice(), 1, "{w}x{h}: the sort chip tapped");
        let filter_cell = Cell::Filter(1);
        let f = rect_of(&p, filter_cell);
        p.tap_rect(f);
        p.frames(12);
        let view = p.app.phone_library().unwrap();
        assert_eq!(view.filter_choice(), 1, "{w}x{h}: the filter chip tapped");
    }
}

#[test]
fn a_long_press_on_a_poster_offers_favourite_and_shows_a_toast() {
    for (w, h, density, safe) in [PHONE_SIZES[0], PHONE_SIZES[2]] {
        let mut p = open(w, h, density, safe);
        let first = rect_of(&p, Cell::Item(0, 0));
        let (x, y) = first.center();
        p.touch(TouchPhase::Started, x, y);
        for _ in 0..20 {
            p.app.input_tick(0.05);
            p.app.settle(0.05);
            p.st.begin_frame(1.0 / 60.0);
            p.app.paint(&mut p.st, p.w, p.h);
        }
        p.touch(TouchPhase::Ended, x, y);
        p.frames(3);
        let toast = p.app.toast_text().unwrap_or("");
        assert!(
            toast.contains("favourite"),
            "{w}x{h}: long press gave {toast:?}"
        );
        assert_eq!(
            p.app.details_open(),
            0,
            "{w}x{h}: a long press opened details"
        );
    }
}

#[test]
fn keys_walk_the_chips_and_the_posters_and_select_opens_details() {
    let mut p = open(PHONES[0].0, PHONES[0].1, PHONES[0].2, PHONES[0].3);
    for _ in 0..4 {
        p.app.press(Key::Down);
        p.frames(12);
    }
    assert_eq!(p.app.focused().map(|f| f.0), Some(6));
    p.app.press(Key::Select);
    p.frames(12);
    assert_eq!(p.app.details_open(), 1);
}

#[test]
fn a_tv_sized_window_keeps_the_tv_library() {
    for (w, h, density) in [(1280.0, 800.0, 1.0), (1920.0, 1080.0, 1.0)] {
        let p = open(w, h, density, [0.0; 4]);
        assert!(p.app.phone_library().is_none(), "{w}x{h}");
        assert!(
            p.app.slot_rect(0, 0).is_some(),
            "{w}x{h}: the TV filter row"
        );
    }
}

#[test]
fn a_drag_does_not_open_details_and_a_tap_does() {
    let mut p = open(PHONES[0].0, PHONES[0].1, PHONES[0].2, PHONES[0].3);
    p.drag((195.0, 700.0), (195.0, 300.0));
    p.frames(30);
    assert_eq!(p.app.details_open(), 0);
    let visible = returns_visible(&p, 0.0, 844.0);
    p.tap_rect(visible);
    assert_eq!(p.app.details_open(), 1);
}

fn returns_visible(p: &Phone, top: f32, bottom: f32) -> Rect {
    items(p)
        .into_iter()
        .map(|(_, r)| r)
        .find(|r| r.y >= top + 40.0 && r.bottom() <= bottom - 40.0)
        .expect("a poster in the middle of the screen")
}
