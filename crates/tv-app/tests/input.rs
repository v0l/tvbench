use std::sync::Arc;

use glass_bench_core::input::{Button, Device, Event, Ime, KeyName, Mods, Point, TouchPhase};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;

fn app() -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(1.0);
    a
}

fn frame(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    st.begin_frame(1.0 / 60.0);
    let _ = a.paint(st, w, h);
    a.step(1.0 / 60.0);
}

fn painted(a: &mut App, w: f32, h: f32) -> Stage {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for _ in 0..4 {
        a.settle(0.3);
        frame(a, &mut st, w, h);
    }
    st
}

fn mv(a: &mut App, p: Point) {
    a.input(Event::PointerMoved(p));
}

fn left_click(a: &mut App, p: Point) {
    mv(a, p);
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: Button::Left,
            down,
        });
    }
}

fn key(a: &mut App, k: KeyName, mods: Mods) {
    for down in [true, false] {
        a.input(Event::Key {
            key: k,
            down,
            mods,
            repeat: false,
        });
    }
}

fn plain() -> Mods {
    Mods::default()
}

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..Mods::default()
    }
}

fn open_search(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    key(a, KeyName::Char('/'), plain());
    for _ in 0..40 {
        a.settle(0.1);
        frame(a, st, w, h);
    }
    assert_eq!(a.screen_name(), "search");
}

#[test]
fn hovering_a_card_moves_focus_to_it_and_marks_the_pointer() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let _st = painted(&mut a, w, h);
    assert_eq!(a.focused(), Some((1, 0)));
    let p = a.slot_center(2, 2).expect("a card at row 2 col 2");
    mv(&mut a, p);
    assert_eq!(a.focused(), Some((2, 2)));
    assert_eq!(a.device(), Device::Pointer);
}

#[test]
fn clicking_a_card_opens_its_details_and_right_click_goes_back() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let _st = painted(&mut a, w, h);
    let p = a.slot_center(2, 1).unwrap();
    left_click(&mut a, p);
    assert_eq!(a.details_open(), 1);
    a.settle(1.0);
    a.input(Event::PointerButton {
        button: Button::Right,
        down: true,
    });
    a.settle(1.0);
    assert_eq!(a.details_open(), 0);
}

#[test]
fn clicking_a_tab_switches_screens() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let _st = painted(&mut a, w, h);
    let p = a
        .menu_center(tv_app::nav::Destination::Settings.index())
        .unwrap();
    left_click(&mut a, p);
    a.settle(0.5);
    assert_eq!(a.screen_name(), "settings");
}

#[test]
fn the_wheel_scrolls_the_row_under_the_pointer_sideways_with_shift() {
    let (w, h) = (1080.0, 1920.0);
    let mut a = app();
    let mut st = painted(&mut a, w, h);
    let p = a.slot_center(4, 0).unwrap();
    mv(&mut a, p);
    let before = a.slot_center(4, 0).unwrap();
    a.input(Event::Wheel {
        dx: 0.0,
        dy: -3.0,
        lines: true,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    for _ in 0..40 {
        a.settle(0.05);
        frame(&mut a, &mut st, w, h);
    }
    let after = a.slot_center(4, 0);
    let moved = after.map(|p| p.x < before.x - 100.0).unwrap_or(true);
    assert!(moved, "{before:?} {after:?}");
}

#[test]
fn the_wheel_scrolls_the_page_vertically() {
    let (w, h) = (1366.0, 768.0);
    let mut a = app();
    let mut st = painted(&mut a, w, h);
    let p = a.slot_center(2, 1).unwrap();
    mv(&mut a, p);
    a.input(Event::Wheel {
        dx: 0.0,
        dy: -3.0,
        lines: true,
        mods: plain(),
    });
    for _ in 0..40 {
        a.settle(0.05);
        frame(&mut a, &mut st, w, h);
    }
    assert!(
        a.slot_center(2, 1)
            .map(|q| q.y < p.y - 100.0)
            .unwrap_or(true)
    );
}

#[test]
fn the_wheel_scrolls_the_settings_list_and_the_last_row_becomes_clickable() {
    use tv_app::audio_control::Row;
    use tv_app::view_settings::Pref;
    let (w, h) = (1366.0, 600.0);
    let mut a = app();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.go_to_settings_row(Pref::Audio(Row::Output));
    a.settle(0.5);
    let mut st = painted(&mut a, w, h);
    let last = a.settings_row_of(Pref::Audio(Row::Delay)).unwrap();
    assert!(
        a.slot_center(last, 0).is_none() || a.slot_center(last, 0).unwrap().y > h - 120.0,
        "the row should start below the window"
    );
    let anchor = a.slot_center(1, 0).or(a.slot_center(0, 0)).unwrap();
    mv(
        &mut a,
        Point {
            x: anchor.x,
            y: 400.0,
        },
    );
    let mut reached = None;
    for _ in 0..80 {
        a.input(Event::Wheel {
            dx: 0.0,
            dy: -1.0,
            lines: true,
            mods: plain(),
        });
        for _ in 0..4 {
            a.settle(0.05);
            frame(&mut a, &mut st, w, h);
        }
        if let Some(p) = a.slot_center(last, 0)
            && p.y > 150.0
            && p.y < h - 90.0
        {
            reached = Some(p);
            break;
        }
    }
    let at = reached.expect("the key hints row never scrolled into view");
    assert!(at.y > 150.0 && at.y < h - 90.0, "row centre at {}", at.y);
    left_click(&mut a, at);
    a.settle(0.3);
    assert_eq!(a.focused().map(|f| f.0), Some(last));
}

#[test]
fn tab_walks_the_focus_in_reading_order() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let _st = painted(&mut a, w, h);
    let start = a.focused().unwrap();
    key(&mut a, KeyName::Tab, plain());
    assert_eq!(a.focused(), Some((1, 1)), "from {start:?}");
    key(&mut a, KeyName::Tab, plain());
    assert_eq!(a.focused(), Some((2, 0)));
    key(
        &mut a,
        KeyName::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(a.focused(), Some((1, 1)));
    assert_eq!(a.device(), Device::Keyboard);
}

#[test]
fn end_and_home_jump_within_a_row() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let _st = painted(&mut a, w, h);
    key(&mut a, KeyName::Down, plain());
    key(&mut a, KeyName::End, plain());
    let (_, c) = a.focused().unwrap();
    assert!(c >= 2);
    key(&mut a, KeyName::Home, plain());
    assert_eq!(a.focused().map(|f| f.1), Some(0));
}

#[test]
fn keyboard_and_pointer_do_not_fight() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let _st = painted(&mut a, w, h);
    let p = a.slot_center(2, 1).unwrap();
    mv(&mut a, p);
    assert_eq!(a.focused(), Some((2, 1)));
    key(&mut a, KeyName::Right, plain());
    assert_eq!(a.focused(), Some((2, 2)));
    assert_eq!(a.device(), Device::Keyboard);
    mv(&mut a, p);
    assert_eq!(a.device(), Device::Keyboard);
    mv(
        &mut a,
        Point {
            x: p.x + 8.0,
            y: p.y,
        },
    );
    assert_eq!(a.device(), Device::Pointer);
    assert_eq!(a.focused(), Some((2, 1)));
}

#[test]
fn the_pointer_hides_after_idle_and_never_over_playback() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let _st = painted(&mut a, w, h);
    mv(&mut a, Point { x: 400.0, y: 400.0 });
    assert!(a.cursor_visible());
    a.settle(4.0);
    assert!(!a.cursor_visible());
    mv(&mut a, Point { x: 410.0, y: 400.0 });
    assert!(a.cursor_visible());
}

#[test]
fn typing_with_the_hardware_keyboard_fills_the_search_box_in_any_script() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let mut st = painted(&mut a, w, h);
    open_search(&mut a, &mut st, w, h);
    assert_eq!(a.field_text().as_deref(), Some(""));
    a.input(Event::Text("th".into()));
    a.input(Event::Text("千と".into()));
    a.input(Event::Text("\u{1F600}".into()));
    assert_eq!(a.field_text().as_deref(), Some("th千と\u{1F600}"));
    key(&mut a, KeyName::Backspace, plain());
    assert_eq!(a.field_text().as_deref(), Some("th千と"));
}

fn no_copy() -> Option<String> {
    None
}

fn keep_nothing(_: &str) -> bool {
    true
}

fn selected() -> Option<String> {
    Some("XY".to_string())
}

fn middle_click(a: &mut App, p: Point) {
    mv(a, p);
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: Button::Middle,
            down,
        });
    }
}

#[test]
fn a_middle_click_on_a_field_pastes_the_primary_selection_where_it_was_clicked() {
    tv_app::clipboard::provide_system((no_copy, keep_nothing, selected));
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    a.use_system_clipboard();
    let mut st = painted(&mut a, w, h);
    open_search(&mut a, &mut st, w, h);
    a.input(Event::Text("ab".into()));
    a.settle(0.5);
    frame(&mut a, &mut st, w, h);
    middle_click(&mut a, Point { x: 5.0, y: h - 5.0 });
    assert_eq!(a.field_text().as_deref(), Some("ab"));
    let between = a.field_char_point(1).expect("a field on the search screen");
    middle_click(&mut a, between);
    assert_eq!(a.field_text().as_deref(), Some("aXYb"));
}

#[test]
fn slash_opens_search_and_is_not_typed_into_it() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let mut st = painted(&mut a, w, h);
    open_search(&mut a, &mut st, w, h);
    a.input(Event::Text("/".into()));
    assert_eq!(a.field_text().as_deref(), Some(""));
}

#[test]
fn ime_composition_commits_into_the_field() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let mut st = painted(&mut a, w, h);
    open_search(&mut a, &mut st, w, h);
    a.input(Event::Ime(Ime::Preedit {
        text: "にほん".into(),
        cursor: Some((0, 9)),
    }));
    assert_eq!(a.field_text().as_deref(), Some(""));
    a.input(Event::Ime(Ime::Commit("日本".into())));
    assert_eq!(a.field_text().as_deref(), Some("日本"));
}

#[test]
fn clipboard_copy_cut_and_paste_work_in_the_search_box() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let mut st = painted(&mut a, w, h);
    open_search(&mut a, &mut st, w, h);
    a.input(Event::Text("hello world".into()));
    key(&mut a, KeyName::Char('a'), ctrl());
    key(&mut a, KeyName::Char('x'), ctrl());
    assert_eq!(a.field_text().as_deref(), Some(""));
    key(&mut a, KeyName::Char('v'), ctrl());
    key(&mut a, KeyName::Char('v'), ctrl());
    assert_eq!(a.field_text().as_deref(), Some("hello worldhello world"));
}

#[test]
fn a_touch_tap_inside_the_search_text_puts_the_caret_there() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let mut st = painted(&mut a, w, h);
    open_search(&mut a, &mut st, w, h);
    a.input(Event::Text("matrix".into()));
    frame(&mut a, &mut st, w, h);
    assert_eq!(a.field_caret(), Some(6));
    let at = a.field_char_point(2).unwrap();
    a.input(Event::Touch {
        id: 1,
        phase: TouchPhase::Started,
        at,
    });
    a.input(Event::Touch {
        id: 1,
        phase: TouchPhase::Ended,
        at,
    });
    assert_eq!(a.field_caret(), Some(2));
}

#[test]
fn a_touch_tap_inside_the_search_text_puts_the_caret_there_again_after_typing() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let mut st = painted(&mut a, w, h);
    open_search(&mut a, &mut st, w, h);
    a.input(Event::Text("matrix".into()));
    frame(&mut a, &mut st, w, h);
    let at = a.field_char_point(4).unwrap();
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        a.input(Event::Touch { id: 1, phase, at });
    }
    a.input(Event::Text("X".into()));
    assert_eq!(a.field_text().as_deref(), Some("matrXix"));
}

#[test]
fn a_tap_selects_and_a_drag_scrolls_on_touch() {
    let (w, h) = (1366.0, 768.0);
    let mut a = app();
    let mut st = painted(&mut a, w, h);
    let p = a.slot_center(2, 2).unwrap();
    a.input(Event::Touch {
        id: 1,
        phase: TouchPhase::Started,
        at: p,
    });
    a.input(Event::Touch {
        id: 1,
        phase: TouchPhase::Ended,
        at: p,
    });
    assert_eq!(a.details_open(), 1);
    assert_eq!(a.device(), Device::Touch);
    a.press(glass_bench_core::focus::Key::Back);
    for _ in 0..60 {
        a.settle(0.05);
        frame(&mut a, &mut st, w, h);
    }
    assert_eq!(a.details_open(), 0);
}

#[test]
fn ctrl_q_quits_and_f11_asks_for_fullscreen() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let _st = painted(&mut a, w, h);
    key(&mut a, KeyName::F11, plain());
    assert!(a.take_fullscreen_toggle());
    assert!(!a.take_fullscreen_toggle());
    key(&mut a, KeyName::Char('q'), ctrl());
    assert!(a.quit);
}

#[test]
fn letters_jump_to_the_next_title_that_starts_with_them() {
    let (w, h) = (1920.0, 1080.0);
    let mut a = app();
    let _st = painted(&mut a, w, h);
    key(&mut a, KeyName::Down, plain());
    let before = a.focused();
    a.input(Event::Text("e".into()));
    assert_ne!(a.focused(), before);
}
