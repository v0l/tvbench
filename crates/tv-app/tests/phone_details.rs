#[path = "common/phone.rs"]
mod phone;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::TouchPhase;
use glass_bench_core::scale::MIN_TOUCH_DP;
use phone::{PHONES, Phone};
use tv_app::scenes::{CJK_MOVIE, LONG_MOVIE, MANY_SEASONS, NO_SPACES, find};
use tv_app::view_details::{Cell, HERO, PLOT, TITLE};

const SCENES: [&str; 4] = [LONG_MOVIE, NO_SPACES, CJK_MOVIE, MANY_SEASONS];

fn open(at: (f32, f32, f32, [f32; 4]), title: &str) -> Phone {
    let (w, h, density, safe) = at;
    let mut p = Phone::new(w, h, density, safe);
    let id = find(&p.app, title).unwrap_or_else(|| panic!("no {title}"));
    p.app.open_details(&id);
    p.app.wait_loaded();
    p.frames(12);
    p
}

fn targets(p: &Phone) -> Vec<(Cell, Rect)> {
    p.app
        .phone_details()
        .expect("details")
        .phone_targets()
        .to_vec()
}

fn placed(p: &Phone, id: glass_bench_widgets::Id) -> Rect {
    p.app
        .phone_details()
        .expect("details")
        .phone_placed(id)
        .expect("placed")
}

fn top(p: &Phone, cell: Cell) -> f32 {
    targets(p)
        .iter()
        .find(|(c, _)| *c == cell)
        .unwrap_or_else(|| panic!("no {cell:?}"))
        .1
        .y
}

#[test]
fn details_is_one_column_of_full_width_blocks_on_every_phone() {
    for at in PHONES {
        for title in SCENES {
            let p = open(at, title);
            let (w, h, density, safe) = at;
            let what = format!("{title} at {w}x{h}");
            let dw = w / density;
            let column = dw - safe[0] - safe[2] - 32.0;
            for id in [HERO, TITLE, PLOT] {
                let r = placed(&p, id);
                assert!((r.x - safe[0] - 16.0).abs() < 1.0, "{what}: {r:?}");
                assert!(r.w <= column + 1.0, "{what}: {r:?} wider than the column");
                assert!(r.h > 0.0, "{what}: {r:?}");
            }
            assert!((placed(&p, HERO).w - column).abs() < 1.0, "{what}");
            assert!(placed(&p, TITLE).y >= placed(&p, HERO).bottom(), "{what}");
            assert!(placed(&p, PLOT).y >= placed(&p, TITLE).bottom(), "{what}");
            let all = targets(&p);
            assert!(all.iter().any(|(c, _)| *c == Cell::Action(0)), "{what}");
            let mut below = placed(&p, PLOT).bottom();
            for (cell, r) in &all {
                assert!(r.h >= MIN_TOUCH_DP, "{what} {cell:?}: {r:?}");
                assert!((r.w - column).abs() < 1.0, "{what} {cell:?}: {r:?}");
                assert!(r.y >= below - 0.5, "{what} {cell:?}: {r:?} overlaps");
                below = r.bottom();
            }
            assert!(h / density > 0.0);
        }
    }
}

#[test]
fn a_long_title_wraps_instead_of_being_cut() {
    let short = open(PHONES[0], CJK_MOVIE);
    let long = open(PHONES[4], LONG_MOVIE);
    assert!(placed(&long, TITLE).h > placed(&short, TITLE).h * 1.5);
}

#[test]
fn a_drag_scrolls_to_the_last_of_thirty_seasons_and_the_fling_carries_on() {
    let mut p = open(PHONES[0], MANY_SEASONS);
    let start = top(&p, Cell::Action(0));
    p.drag((200.0, 700.0), (200.0, 500.0));
    p.frames(1);
    let at_release = top(&p, Cell::Action(0));
    p.frames(30);
    let coasted = top(&p, Cell::Action(0));
    assert!(at_release < start - 100.0, "{start} {at_release}");
    assert!(coasted < at_release - 100.0, "{at_release} {coasted}");
    for _ in 0..12 {
        p.drag((200.0, 700.0), (200.0, 150.0));
        p.frames(20);
    }
    let (_, last) = *targets(&p)
        .iter()
        .find(|(c, _)| *c == Cell::Child(29))
        .expect("the thirtieth season");
    assert!(last.bottom() <= 844.0 - 34.0 + 0.5, "{last:?}");
    assert_eq!(p.app.details_open(), 1);
}

#[test]
fn a_tap_on_a_season_opens_it_and_a_swipe_from_the_edge_goes_back() {
    for at in [PHONES[0], PHONES[2]] {
        let mut p = open(at, MANY_SEASONS);
        let (w, h, density, _) = at;
        for _ in 0..3 {
            p.drag(
                (w / density * 0.5, h / density * 0.8),
                (w / density * 0.5, 100.0),
            );
            p.frames(20);
        }
        let (_, season) = *targets(&p)
            .iter()
            .find(|(c, r)| matches!(c, Cell::Child(_)) && r.y > 100.0)
            .expect("a season on screen");
        p.tap_rect(season);
        assert_eq!(p.app.details_open(), 2, "{w}x{h}");
        p.frames(12);
        p.touch(TouchPhase::Started, 6.0, 300.0);
        for x in [60.0, 160.0, 300.0] {
            p.touch(TouchPhase::Moved, x, 305.0);
        }
        p.touch(TouchPhase::Ended, 300.0, 305.0);
        p.frames(30);
        assert_eq!(p.app.details_open(), 1, "{w}x{h}");
    }
}

#[test]
fn the_back_pill_is_finger_sized_clear_of_the_hero_and_goes_back() {
    for at in PHONES {
        let (w, h, density, safe) = at;
        let mut p = open(at, LONG_MOVIE);
        p.drag((w / density * 0.5, 200.0), (w / density * 0.5, 260.0));
        p.frames(20);
        let design = tv_app::layout::Layout::new(w, h, 0).scale / density;
        let r = p.app.back_control_rect().expect("a back pill");
        let r = Rect::new(r.x * design, r.y * design, r.w * design, r.h * design);
        assert!(r.w >= MIN_TOUCH_DP - 0.1, "{w}x{h}: {r:?}");
        assert!(r.h >= MIN_TOUCH_DP - 0.1, "{w}x{h}: {r:?}");
        assert!(r.x >= safe[0] && r.y >= safe[1], "{w}x{h}: {r:?}");
        for (cell, t) in targets(&p) {
            assert!(
                t.y >= r.bottom() || t.bottom() <= safe[1],
                "{w}x{h} {cell:?}"
            );
        }
        p.tap_rect(r);
        p.frames(20);
        assert_eq!(p.app.details_open(), 0, "{w}x{h}");
    }
}

#[test]
fn a_tap_on_play_starts_playback() {
    let mut p = open(PHONES[0], LONG_MOVIE);
    while targets(&p)[0].1.bottom() > 800.0 {
        p.drag((200.0, 700.0), (200.0, 400.0));
        p.frames(20);
    }
    let (_, play) = targets(&p)[0];
    p.tap_rect(play);
    assert!(p.app.playing.is_some());
}

#[test]
fn keys_walk_the_actions_and_then_the_seasons() {
    let mut p = open((390.0, 844.0, 1.0, [0.0; 4]), MANY_SEASONS);
    let actions = p.app.details_buttons().len();
    for _ in 0..actions + 3 {
        p.app.press(Key::Down);
        p.frames(12);
    }
    assert_eq!(p.app.focused(), Some((actions + 3, 0)));
    p.frames(20);
    let r = p.app.slot_rect(actions + 3, 0).expect("the focused season");
    let tall = tv_app::layout::Layout::new(390.0, 844.0, 0).h;
    assert!((r.center().1 / tall - tv_core::scroll::ANCHOR).abs() < 0.03);
}

#[test]
fn a_tv_sized_window_keeps_the_tv_details() {
    for (w, h) in [(1280.0, 800.0), (1920.0, 1080.0)] {
        let p = open((w, h, 1.0, [0.0; 4]), LONG_MOVIE);
        assert!(targets(&p).is_empty(), "{w}x{h}");
        assert!(p.app.slot_rect(0, 0).is_some(), "{w}x{h}");
    }
}
