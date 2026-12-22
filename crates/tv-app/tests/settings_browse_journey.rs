use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Button, Event, Point, TouchPhase};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::settings_registry::CategoryId;
use tv_app::stage::Stage;
use tv_app::view_settings::{Level, Pref};

const SIZES: [(f32, f32); 2] = [(1280.0, 720.0), (390.0, 844.0)];

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        a.settle(0.05);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
    }
}

fn snapshot(a: &App) -> (String, String) {
    (
        format!("{:?}", a.env.settings),
        format!("{:?}", a.env.audio.settings),
    )
}

fn start(st: &mut Stage, w: f32, h: f32) -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.press(Key::Back);
    frames(&mut a, st, w, h, 20);
    a
}

fn focus_picker_row(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    for _ in 0..12 {
        if a.settings_view().unwrap().focused_pref() == Some(Pref::DeinterlaceQuality) {
            return;
        }
        a.press(Key::Down);
        frames(a, st, w, h, 10);
    }
    panic!("never reached the picker row");
}

fn assert_on_category_list(a: &App, how: &str) {
    let v = a.settings_view().unwrap();
    assert_eq!(a.screen_name(), "settings", "{how}");
    assert_eq!(v.level(), Level::Column, "{how}");
    assert_eq!(v.category(), CategoryId::Picture, "{how}");
}

fn assert_on_picker_row(a: &App, how: &str) {
    let v = a.settings_view().unwrap();
    assert_eq!(v.level(), Level::Rows, "{how}");
    assert_eq!(v.focused_pref(), Some(Pref::DeinterlaceQuality), "{how}");
}

fn picture_cell(a: &App) -> (usize, usize) {
    let i = a
        .settings_view()
        .unwrap()
        .categories()
        .iter()
        .position(|c| *c == CategoryId::Picture)
        .unwrap();
    (i, 0)
}

fn row_cell(a: &App) -> (usize, usize) {
    a.focused().unwrap()
}

fn click(a: &mut App, p: Point) {
    a.input(Event::PointerMoved(p));
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: Button::Left,
            down,
        });
    }
}

fn tap(a: &mut App, p: Point) {
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        a.input(Event::Touch {
            id: 1,
            phase,
            at: p,
        });
    }
}

fn journey(w: f32, h: f32, how: &str) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = start(&mut st, w, h);
    let before = snapshot(&a);
    assert_eq!(a.screen_name(), "settings");
    let hit: &dyn Fn(&mut App, Point) = match how {
        "pointer" => &click,
        "touch" => &tap,
        _ => &|_, _| {},
    };
    if how == "keys" {
        a.press(Key::Down);
        assert_eq!(a.settings_view().unwrap().category(), CategoryId::Picture);
        a.press(Key::Select);
    } else {
        let (r, c) = picture_cell(&a);
        let p = a.slot_center(r, c).expect("the Picture row is drawn");
        hit(&mut a, p);
    }
    frames(&mut a, &mut st, w, h, 20);
    assert_eq!(
        a.settings_view().unwrap().level(),
        Level::Rows,
        "{how}: Picture opens its page"
    );
    assert_eq!(
        a.settings_view().unwrap().category(),
        CategoryId::Picture,
        "{how}"
    );

    focus_picker_row(&mut a, &mut st, w, h);
    assert_on_picker_row(&a, how);
    if how == "keys" {
        a.press(Key::Select);
    } else {
        let (r, c) = row_cell(&a);
        let p = a.slot_center(r, c).expect("the picker row is drawn");
        hit(&mut a, p);
    }
    frames(&mut a, &mut st, w, h, 20);
    assert_eq!(
        a.settings_view().unwrap().focused_pref(),
        None,
        "{how}: the option page is open"
    );
    if how == "keys" || how == "pointer" || how == "touch" {
        frames(&mut a, &mut st, w, h, 5);
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let dir = std::path::Path::new("../../target/shots");
        std::fs::create_dir_all(dir).unwrap();
        glass_bench_render::image_out::write_png(
            &dir.join(format!(
                "journey_{how}_picker_{}x{}.png",
                w as u32, h as u32
            )),
            fw,
            fh,
            &rgba,
        )
        .unwrap();
    }

    a.press(Key::Back);
    frames(&mut a, &mut st, w, h, 20);
    assert_on_picker_row(&a, &format!("{how}: back from the picker"));
    a.press(Key::Back);
    frames(&mut a, &mut st, w, h, 20);
    assert_on_category_list(&a, &format!("{how}: back from the page"));
    assert_eq!(
        snapshot(&a),
        before,
        "{how}: browsing changed a stored setting"
    );
}

#[test]
fn browsing_to_a_picker_and_back_by_keys_keeps_the_row_and_changes_nothing() {
    for (w, h) in SIZES {
        journey(w, h, "keys");
    }
}

#[test]
fn browsing_to_a_picker_and_back_by_pointer_click_keeps_the_row_and_changes_nothing() {
    for (w, h) in SIZES {
        journey(w, h, "pointer");
    }
}

#[test]
fn browsing_to_a_picker_and_back_by_touch_tap_keeps_the_row_and_changes_nothing() {
    for (w, h) in SIZES {
        journey(w, h, "touch");
    }
}
