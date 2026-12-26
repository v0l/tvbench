use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Button, Event, Point, TouchPhase};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::settings_registry::CategoryId;
use tv_app::stage::Stage;
use tv_app::view_settings::Level;

const WIDE: (f32, f32) = (1280.0, 720.0);
const PHONE: (f32, f32) = (390.0, 844.0);
const SIZES: [(f32, f32); 4] = [(1920.0, 1080.0), WIDE, PHONE, (412.0, 900.0)];
const WAYS: [&str; 2] = ["pointer", "touch"];

fn frames(a: &mut App, st: &mut Stage, size: (f32, f32), n: usize) {
    for _ in 0..n {
        a.settle(0.05);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, size.0, size.1);
    }
}

fn start(st: &mut Stage, size: (f32, f32)) -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.press(Key::Back);
    frames(&mut a, st, size, 20);
    a
}

fn act(a: &mut App, how: &str, p: Point) {
    match how {
        "pointer" => {
            a.input(Event::PointerMoved(p));
            for down in [true, false] {
                a.input(Event::PointerButton {
                    button: Button::Left,
                    down,
                });
            }
        }
        _ => {
            for phase in [TouchPhase::Started, TouchPhase::Ended] {
                a.input(Event::Touch {
                    id: 1,
                    phase,
                    at: p,
                });
            }
        }
    }
}

fn category_index(a: &App, cat: CategoryId) -> usize {
    a.settings_view()
        .unwrap()
        .categories()
        .iter()
        .position(|c| *c == cat)
        .unwrap()
}

fn category_point(a: &App, cat: CategoryId) -> Option<Point> {
    a.settings_category_point(category_index(a, cat))
}

fn way_out(a: &mut App, st: &mut Stage, size: (f32, f32)) -> Option<Point> {
    let _ = a.paint(st, size.0, size.1);
    a.back_control_point()
}

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

#[test]
fn every_category_can_be_tapped_from_inside_another_one_at_every_wide_size() {
    for size in SIZES {
        if size.0 < 700.0 {
            continue;
        }
        for how in WAYS {
            let mut st = stage();
            let mut a = start(&mut st, size);
            let cats: Vec<CategoryId> = a.settings_view().unwrap().categories().to_vec();
            let first = category_point(&a, cats[0]).expect("the category column is drawn");
            act(&mut a, how, first);
            frames(&mut a, &mut st, size, 12);
            assert_eq!(
                a.settings_view().unwrap().level(),
                Level::Rows,
                "{how} {size:?}"
            );
            for cat in cats.iter().skip(1).chain(cats.iter().take(1)) {
                let Some(p) = category_point(&a, *cat) else {
                    panic!(
                        "{how} {size:?}: {cat:?} has no place to tap while another page is open"
                    );
                };
                act(&mut a, how, p);
                frames(&mut a, &mut st, size, 12);
                let v = a.settings_view().unwrap();
                assert_eq!(
                    v.category(),
                    *cat,
                    "{how} {size:?}: tapping {cat:?} in the list while inside another category"
                );
                assert_eq!(a.screen_name(), "settings", "{how} {size:?}");
            }
        }
    }
}

#[test]
fn a_page_always_has_a_way_out_that_a_finger_or_a_mouse_can_press() {
    for size in SIZES {
        for how in WAYS {
            let mut st = stage();
            let mut a = start(&mut st, size);
            let p = category_point(&a, CategoryId::Picture).expect("Picture is drawn");
            act(&mut a, how, p);
            frames(&mut a, &mut st, size, 12);
            assert_eq!(
                a.settings_view().unwrap().level(),
                Level::Rows,
                "{how} {size:?}: Picture opens"
            );
            let out = way_out(&mut a, &mut st, size);
            let wide = size.0 >= 700.0;
            if wide {
                let other = category_point(&a, CategoryId::Sound).unwrap_or_else(|| {
                    panic!("{how} {size:?}: no category to tap from inside a page")
                });
                act(&mut a, how, other);
                frames(&mut a, &mut st, size, 12);
                assert_eq!(
                    a.settings_view().unwrap().category(),
                    CategoryId::Sound,
                    "{how} {size:?}"
                );
                continue;
            }
            let Some(out) = out else {
                panic!(
                    "{how} {size:?}: inside Picture there is nothing to press to get back to the list"
                );
            };
            assert!(
                out.x >= 0.0 && out.x <= size.0 && out.y >= 0.0 && out.y <= size.1,
                "{how} {size:?}: the way out is off screen at {out:?}"
            );
            act(&mut a, how, out);
            frames(&mut a, &mut st, size, 12);
            let v = a.settings_view().unwrap();
            assert_eq!(
                v.level(),
                Level::Column,
                "{how} {size:?}: the way out returns to the category list"
            );
            assert_eq!(v.category(), CategoryId::Picture, "{how} {size:?}");
            assert_eq!(a.screen_name(), "settings", "{how} {size:?}");
        }
    }
}

#[test]
fn keys_walk_every_category_in_and_out_and_always_land_where_they_left() {
    for size in SIZES {
        let mut st = stage();
        let mut a = start(&mut st, size);
        let cats: Vec<CategoryId> = a.settings_view().unwrap().categories().to_vec();
        for (i, cat) in cats.iter().enumerate() {
            let v = a.settings_view().unwrap();
            assert_eq!(
                v.level(),
                Level::Column,
                "{size:?}: at the list before {cat:?}"
            );
            assert_eq!(
                v.category(),
                *cat,
                "{size:?}: Down reached the wrong category"
            );

            a.press(Key::Select);
            frames(&mut a, &mut st, size, 12);
            let v = a.settings_view().unwrap();
            assert_eq!(v.level(), Level::Rows, "{size:?}: Select opens {cat:?}");
            assert_eq!(
                v.category(),
                *cat,
                "{size:?}: Select opened another category"
            );
            let rows = v.shown_row_count();
            assert!(rows > 0, "{size:?}: {cat:?} opened with no row to focus");
            assert!(
                a.focused().is_some(),
                "{size:?}: nothing is focused inside {cat:?}"
            );

            for _ in 0..rows + 2 {
                a.press(Key::Down);
            }
            frames(&mut a, &mut st, size, 12);
            assert_eq!(
                a.settings_view().unwrap().category(),
                *cat,
                "{size:?}: Down past the last row of {cat:?} left the category"
            );
            assert_eq!(a.screen_name(), "settings", "{size:?}: Down left Settings");

            a.press(Key::Left);
            frames(&mut a, &mut st, size, 6);
            assert_eq!(
                a.screen_name(),
                "settings",
                "{size:?}: Left inside {cat:?} left Settings"
            );
            assert_eq!(
                a.settings_view().unwrap().category(),
                *cat,
                "{size:?}: Left changed category"
            );

            if a.settings_view().unwrap().level() == Level::Rows {
                a.press(Key::Back);
                frames(&mut a, &mut st, size, 12);
            }
            let v = a.settings_view().unwrap();
            assert_eq!(
                v.level(),
                Level::Column,
                "{size:?}: Back from {cat:?} returns to the list"
            );
            assert_eq!(
                v.category(),
                *cat,
                "{size:?}: Back from {cat:?} landed on another category"
            );
            assert_eq!(
                a.screen_name(),
                "settings",
                "{size:?}: Back from {cat:?} left Settings"
            );

            a.press(Key::Select);
            frames(&mut a, &mut st, size, 12);
            a.press(Key::Back);
            frames(&mut a, &mut st, size, 12);
            assert_eq!(
                a.settings_view().unwrap().category(),
                *cat,
                "{size:?}: in and out of {cat:?} a second time"
            );

            if i + 1 < cats.len() {
                a.press(Key::Down);
                frames(&mut a, &mut st, size, 6);
            }
        }
        a.press(Key::Down);
        frames(&mut a, &mut st, size, 6);
        assert_eq!(
            a.settings_view().unwrap().category(),
            *cats.last().unwrap(),
            "{size:?}: Down on the last category stays there"
        );
        for _ in 0..cats.len() + 1 {
            a.press(Key::Up);
        }
        frames(&mut a, &mut st, size, 6);
        assert_eq!(
            a.screen_name(),
            "settings",
            "{size:?}: Up from the top stays on Settings"
        );
        assert!(
            a.menu_has_focus(),
            "{size:?}: Up from the first category reaches the menu"
        );
    }
}

#[test]
fn mixing_a_tap_and_keys_never_leaves_focus_somewhere_the_keys_cannot_reach() {
    for size in SIZES {
        if size.0 < 700.0 {
            continue;
        }
        for how in WAYS {
            let mut st = stage();
            let mut a = start(&mut st, size);
            let sound = category_point(&a, CategoryId::Sound).expect("Sound is drawn");
            act(&mut a, how, sound);
            frames(&mut a, &mut st, size, 12);
            assert_eq!(
                a.settings_view().unwrap().category(),
                CategoryId::Sound,
                "{how} {size:?}"
            );
            a.press(Key::Down);
            frames(&mut a, &mut st, size, 6);
            let v = a.settings_view().unwrap();
            assert_eq!(
                v.level(),
                Level::Rows,
                "{how} {size:?}: a key after a tap stays in the rows"
            );
            assert_eq!(v.category(), CategoryId::Sound, "{how} {size:?}");
            assert!(
                v.focused_pref().is_some(),
                "{how} {size:?}: a key after a tap focuses a row"
            );

            let picture = category_point(&a, CategoryId::Picture).expect("Picture is drawn");
            act(&mut a, how, picture);
            frames(&mut a, &mut st, size, 12);
            a.press(Key::Back);
            frames(&mut a, &mut st, size, 12);
            let v = a.settings_view().unwrap();
            assert_eq!(
                v.level(),
                Level::Column,
                "{how} {size:?}: Back after a tapped category"
            );
            assert_eq!(
                v.category(),
                CategoryId::Picture,
                "{how} {size:?}: Back returns to the category that was tapped, not the one before it"
            );
            a.press(Key::Down);
            frames(&mut a, &mut st, size, 6);
            assert_eq!(
                a.settings_view().unwrap().category(),
                CategoryId::Sound,
                "{how} {size:?}: Down from Picture is Sound"
            );
        }
    }
}

#[test]
fn left_from_a_row_goes_to_the_category_list_or_changes_the_row_and_never_loses_focus() {
    for size in SIZES {
        let wide = size.0 >= 700.0;
        let mut st = stage();
        let mut a = start(&mut st, size);
        let cats: Vec<CategoryId> = a.settings_view().unwrap().categories().to_vec();
        for (i, cat) in cats.iter().enumerate() {
            for _ in 0..cats.len() {
                if a.settings_view().unwrap().category() == *cat {
                    break;
                }
                a.press(Key::Down);
                frames(&mut a, &mut st, size, 6);
            }
            assert_eq!(a.settings_view().unwrap().category(), *cat, "{size:?}");
            a.press(Key::Select);
            frames(&mut a, &mut st, size, 12);
            let row = a.settings_view().unwrap().focused_pref();
            a.press(Key::Left);
            frames(&mut a, &mut st, size, 8);
            let v = a.settings_view().unwrap();
            assert_eq!(v.category(), *cat, "{size:?}: Left changed the category");
            assert!(
                !v.focus_is_in_the_other_pane(),
                "{size:?} {cat:?}: after Left on {row:?} the highlight is in one pane and the keys act on the other"
            );
            match v.level() {
                Level::Rows => assert_eq!(
                    v.focused_pref(),
                    row,
                    "{size:?} {cat:?}: Left stayed in the rows, so it stays on its row"
                ),
                Level::Column => assert!(
                    wide,
                    "{size:?} {cat:?}: Left closed the page on a layout with no list beside it"
                ),
            }
            let at_list = v.level() == Level::Column;
            a.press(Key::Down);
            frames(&mut a, &mut st, size, 8);
            let v = a.settings_view().unwrap();
            assert!(
                !v.focus_is_in_the_other_pane(),
                "{size:?} {cat:?}: after Down"
            );
            if at_list {
                let next = cats.get(i + 1).unwrap_or(cat);
                assert_eq!(
                    v.category(),
                    *next,
                    "{size:?}: Down in the category list after Left from {cat:?}"
                );
                assert_eq!(v.level(), Level::Column, "{size:?}");
            } else {
                assert_eq!(v.category(), *cat, "{size:?}: Down inside {cat:?}");
            }
            for _ in 0..3 {
                if a.settings_view().unwrap().level() == Level::Column {
                    break;
                }
                a.press(Key::Back);
                frames(&mut a, &mut st, size, 12);
            }
            assert_eq!(
                a.settings_view().unwrap().level(),
                Level::Column,
                "{size:?} {cat:?}"
            );
        }
    }
}

#[test]
fn the_way_out_is_big_enough_to_tap_and_covers_no_row_or_category() {
    for size in SIZES {
        let mut st = stage();
        let mut a = start(&mut st, size);
        a.input(Event::Touch {
            id: 1,
            phase: TouchPhase::Started,
            at: Point {
                x: 2.0,
                y: size.1 - 2.0,
            },
        });
        a.input(Event::Touch {
            id: 1,
            phase: TouchPhase::Ended,
            at: Point {
                x: 2.0,
                y: size.1 - 2.0,
            },
        });
        frames(&mut a, &mut st, size, 4);
        assert!(
            way_out(&mut a, &mut st, size).is_none() || size.0 < 700.0,
            "{size:?}: at the category list there is nothing to go back to"
        );
        let p = category_point(&a, CategoryId::Picture).expect("Picture is drawn");
        act(&mut a, "touch", p);
        frames(&mut a, &mut st, size, 12);
        let _ = a.paint(&mut st, size.0, size.1);
        if size.0 >= 700.0 {
            assert!(
                a.back_control_point().is_none(),
                "{size:?}: with the category list beside the rows no Back control is needed"
            );
            continue;
        }
        let pill = a
            .back_control_rect()
            .expect("the Back control is drawn inside a page");
        let min = glass_bench_core::scale::MIN_TOUCH_DP;
        assert!(
            pill.w >= min && pill.h >= min,
            "{size:?}: the Back control is {}x{}, a finger needs {min}",
            pill.w,
            pill.h
        );
        assert!(
            pill.x >= 0.0
                && pill.y >= 0.0
                && pill.right() <= a.env.layout.w
                && pill.bottom() <= a.env.layout.h,
            "{size:?}: the Back control is partly off screen: {pill:?}"
        );
        let menu: Vec<glass_bench_core::geom::Rect> =
            (0..8).filter_map(|tab| a.menu_tab_rect(tab)).collect();
        assert!(!menu.is_empty(), "{size:?}: the top menu is drawn");
        for tab in &menu {
            assert!(
                pill.intersect(tab).is_none(),
                "{size:?}: the Back control {pill:?} sits on the menu tab {tab:?}"
            );
        }
        for (row, col) in a.focus_cells() {
            let Some(c) = a.slot_center(row, col) else {
                continue;
            };
            let (x, y) = (c.x / a.env.layout.scale, c.y / a.env.layout.scale);
            assert!(
                !pill.contains(x, y),
                "{size:?}: the Back control covers the row at {row},{col}"
            );
        }
    }
}

#[test]
fn an_open_picker_has_a_way_out_that_a_finger_or_a_mouse_can_press() {
    for size in [WIDE, PHONE] {
        for how in WAYS {
            let mut st = stage();
            let mut a = start(&mut st, size);
            a.go_to_settings_row(tv_app::view_settings::Pref::DeinterlaceQuality);
            frames(&mut a, &mut st, size, 12);
            let (r, c) = a.focused().unwrap();
            let row = a.slot_center(r, c).expect("the picker row is drawn");
            act(&mut a, how, row);
            frames(&mut a, &mut st, size, 12);
            assert_eq!(
                a.settings_view().unwrap().focused_pref(),
                None,
                "{how} {size:?}: the option list is open"
            );
            let Some(out) = way_out(&mut a, &mut st, size) else {
                panic!(
                    "{how} {size:?}: an open option list has nothing to press to leave it unchanged"
                );
            };
            let before = format!("{:?}", a.env.settings);
            act(&mut a, how, out);
            frames(&mut a, &mut st, size, 12);
            assert_eq!(
                a.settings_view().unwrap().focused_pref(),
                Some(tv_app::view_settings::Pref::DeinterlaceQuality),
                "{how} {size:?}: leaving the option list returns to its row"
            );
            assert_eq!(
                format!("{:?}", a.env.settings),
                before,
                "{how} {size:?}: nothing changed"
            );
        }
    }
}
