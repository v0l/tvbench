#[path = "common/phone.rs"]
mod phone;

use std::sync::Arc;
use std::time::Duration;

use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Event, Ime, TouchPhase};
use glass_bench_core::scale::MIN_TOUCH_DP;
use glass_bench_core::text_field::TextState;
use phone::{PHONES, Phone};
use tv_app::scenes::violations;
use tv_app::setup_boot;
use tv_app::view_sources::Cell;
use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs};
use tv_core::sources::editor::{PickItem, Row, Stage};

type Size = (f32, f32, f32, [f32; 4]);

const REASON: &str = "192.168.1.77 answered on port 8096 but it is not a media server this app can \
                      talk to, the reply was an HTML login page from a router";

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-phonesrc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn until(p: &mut Phone, what: &str, mut done: impl FnMut(&Phone) -> bool) {
    for _ in 0..200 {
        if done(p) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
        p.frames(1);
    }
    panic!("{what} never happened");
}

fn open(at: Size, name: &str, jelly: FakeBackend) -> Phone {
    let (w, h, density, safe) = at;
    let dir = temp(&format!("{name}-{w}x{h}"));
    let conns = fake_connectors(
        Arc::new(jelly),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = setup_boot::runner(Arc::new(FakeNetwork::wired()), conns.clone(), dir.clone());
    let factory = setup_boot::factory(fake_specs(), conns, dir.clone());
    let mut p = Phone::new(w, h, density, safe);
    tv_app::config::override_config_dir_on_this_thread(Some(dir));
    p.app.begin_setup(runner, factory);
    until(&mut p, "the search", |p| {
        p.app.setup_editor().is_some_and(|e| !e.is_detecting())
    });
    p.frames(8);
    p
}

fn found_one() -> FakeBackend {
    FakeBackend::new().with_found(vec![fake_found("Living room", "http://192.168.1.20:8096")])
}

fn targets(p: &Phone) -> Vec<(Cell, Rect)> {
    p.app
        .source_ui()
        .expect("source flow")
        .phone_targets()
        .to_vec()
}

fn rect(p: &Phone, cell: Cell) -> Rect {
    targets(p)
        .into_iter()
        .find(|(c, _)| *c == cell)
        .unwrap_or_else(|| panic!("{cell:?} is not on the page"))
        .1
}

fn stage(p: &Phone) -> Stage {
    p.app.setup_editor().expect("editor").stage.clone()
}

fn show(p: &mut Phone, cell: Cell) -> Rect {
    for _ in 0..20 {
        let r = rect(p, cell);
        if r.y >= MIN_TOUCH_DP && r.bottom() <= p.h / p.density {
            return r;
        }
        let x = p.w / p.density * 0.5;
        let h = p.h / p.density;
        let to = if r.y < MIN_TOUCH_DP { 0.65 } else { 0.35 };
        p.pan((x, h * 0.5), (x, h * to));
    }
    panic!("{cell:?} never scrolled into view");
}

fn tap(p: &mut Phone, cell: Cell) {
    let r = show(p, cell);
    p.tap_rect(r);
    p.frames(8);
}

fn swipe_back(p: &mut Phone) {
    p.touch(TouchPhase::Started, 4.0, p.h / p.density * 0.5);
    for x in [60.0, 160.0, 280.0] {
        p.touch(TouchPhase::Moved, x, p.h / p.density * 0.5 + 4.0);
    }
    p.touch(TouchPhase::Ended, 280.0, p.h / p.density * 0.5 + 4.0);
    p.frames(12);
}

fn row_of(p: &Phone, wanted: Row) -> Cell {
    let rows = p.app.setup_editor().expect("editor").rows();
    Cell::Row(
        rows.iter()
            .position(|r| r.row == wanted)
            .unwrap_or_else(|| panic!("no {wanted:?} row in {rows:?}")),
    )
}

fn type_on_ime(p: &mut Phone, text: &str) {
    p.app.input(Event::Ime(Ime::Replace(TextState {
        text: text.into(),
        anchor: text.len(),
        caret: text.len(),
        marked: None,
    })));
    p.frames(3);
}

fn text_boxes(p: &mut Phone) -> Vec<(String, f32, f32, f32, f32)> {
    p.frames(6);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    p.st.r.measured_text_boxes(&painter)
}

fn assert_readable(p: &mut Phone, what: &str) {
    let boxes = text_boxes(p);
    let v = violations(&boxes, p.w, p.h, p.h);
    assert!(v.is_empty(), "{what}: {v:#?}");
    let small: Vec<_> = boxes
        .iter()
        .filter(|(t, _, _, _, h)| !t.trim().is_empty() && *h < 12.0 * p.density)
        .collect();
    assert!(small.is_empty(), "{what} has unreadable text: {small:?}");
}

#[test]
fn the_source_types_are_one_column_of_touch_rows_on_a_phone() {
    for at in PHONES {
        let (w, h, density, safe) = at;
        let mut p = open(at, "column", found_one());
        let items = p.app.setup_editor().unwrap().pick_items().len();
        let rows = targets(&p);
        assert_eq!(rows.len(), items, "{w}x{h}");
        let width = w / density;
        let first = rows[0].1;
        for (i, (cell, r)) in rows.iter().enumerate() {
            assert_eq!(*cell, Cell::Row(i), "{w}x{h}");
            assert!(r.h >= MIN_TOUCH_DP, "{w}x{h} {r:?}");
            assert_eq!((r.x, r.w), (first.x, first.w), "{w}x{h} one column");
            assert!(
                r.x >= safe[0] && r.right() <= width - safe[2],
                "{w}x{h} {r:?}"
            );
            assert!(r.w >= width - safe[0] - safe[2] - 40.0, "{w}x{h} {r:?}");
        }
        for pair in rows.windows(2) {
            assert!(pair[1].1.y >= pair[0].1.bottom(), "{w}x{h} {pair:?}");
        }
        assert_readable(&mut p, &format!("pick {w}x{h}"));
        p.still("phone_sources_pick");
    }
}

#[test]
fn a_long_search_diagnostic_wraps_instead_of_running_off_the_screen() {
    for at in [PHONES[0], PHONES[3], PHONES[4]] {
        let (w, h, density, _) = at;
        let jelly = FakeBackend::new().with_rejected(vec![REASON.to_string()]);
        let mut p = open(at, "diag", jelly);
        let x = w / density * 0.5;
        for _ in 0..24 {
            if text_boxes(&mut p)
                .iter()
                .any(|(t, ..)| t.contains("router"))
            {
                break;
            }
            p.drag((x, h / density * 0.8), (x, h / density * 0.6));
            p.frames(8);
        }
        let boxes = text_boxes(&mut p);
        let (_, left, _, bw, bh) = boxes
            .iter()
            .find(|(t, ..)| t.contains("router"))
            .unwrap_or_else(|| panic!("{w}x{h} the whole reason is drawn: {boxes:#?}"));
        assert!(*left >= 0.0 && left + bw <= w, "{w}x{h} {left} {bw}");
        assert!(*bh >= 2.0 * 13.0 * density, "{w}x{h} wraps: {bh}");
        assert_readable(&mut p, &format!("diagnostics {w}x{h}"));
        p.still("phone_sources_diagnostics");
    }
}

#[test]
fn a_form_takes_its_text_from_the_system_keyboard_and_a_swipe_goes_back() {
    for at in [PHONES[0], PHONES[3], PHONES[4]] {
        let (w, h, _, _) = at;
        let mut p = open(at, "ime", found_one());
        let types = p.app.setup_editor().unwrap().detected().len() + 1;
        tap(&mut p, Cell::Row(types));
        assert!(
            matches!(stage(&p), Stage::Form { .. }),
            "{w}x{h} {:?}",
            stage(&p)
        );
        for (cell, r) in targets(&p) {
            assert!(r.h >= MIN_TOUCH_DP, "{w}x{h} {cell:?} {r:?}");
        }
        assert_readable(&mut p, &format!("form {w}x{h}"));
        p.still("phone_sources_form");
        let name = row_of(&p, Row::Field("name"));
        tap(&mut p, name);
        assert!(
            matches!(stage(&p), Stage::Keyboard { .. }),
            "{:?}",
            stage(&p)
        );
        assert!(p.app.ime_wanted(), "{w}x{h} asks for the system keyboard");
        let area = p.app.ime_area().expect("ime area");
        assert!(
            area.y < h * 0.5,
            "{w}x{h} the field stays above the keyboard {area:?}"
        );
        p.app.take_ime_show();
        p.tap_rect(Rect::new(
            area.x / p.density - 2.0,
            area.y / p.density,
            4.0,
            4.0,
        ));
        assert!(
            p.app.take_ime_show(),
            "{w}x{h} a tap on the field reopens it"
        );
        type_on_ime(&mut p, "Attic");
        assert_eq!(p.app.field_text().as_deref(), Some("Attic"), "{w}x{h}");
        assert!(rect(&p, Cell::Done).h >= MIN_TOUCH_DP);
        assert_readable(&mut p, &format!("entry {w}x{h}"));
        p.still("phone_sources_entry");
        tap(&mut p, Cell::Done);
        assert_eq!(
            p.app
                .setup_editor()
                .unwrap()
                .values
                .get("name")
                .map(String::as_str),
            Some("Attic"),
            "{w}x{h}"
        );
        assert!(!p.app.ime_wanted());
        let name = row_of(&p, Row::Field("name"));
        tap(&mut p, name);
        swipe_back(&mut p);
        assert!(
            matches!(stage(&p), Stage::Form { .. }),
            "{w}x{h} {:?}",
            stage(&p)
        );
        swipe_back(&mut p);
        assert!(
            matches!(stage(&p), Stage::Pick { .. }),
            "{w}x{h} {:?}",
            stage(&p)
        );
    }
}

#[test]
fn the_settings_add_source_flow_is_the_phone_list_and_a_swipe_leaves_it() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = Phone::new(w, h, density, safe);
    p.app.open_tab(tv_app::nav::Destination::Settings.index());
    p.frames(3);
    p.app.open_add_source();
    p.frames(12);
    let types = p.app.sources_editor().expect("add flow").types().len();
    assert!(targets(&p).len() >= types);
    for (_, r) in targets(&p) {
        assert!(r.h >= MIN_TOUCH_DP, "{r:?}");
    }
    p.still("phone_sources_add");
    swipe_back(&mut p);
    assert!(!p.app.in_sources());
}

#[test]
fn arrow_keys_scroll_the_focused_row_into_view_during_setup() {
    for at in [PHONES[3], PHONES[4]] {
        let (w, h, density, _) = at;
        let mut p = open(at, "dpad", found_one());
        let last = targets(&p).len() - 1;
        assert!(rect(&p, Cell::Row(last)).bottom() > h / density, "{w}x{h}");
        for _ in 0..last {
            p.app.press(glass_bench_core::focus::Key::Down);
            p.frames(4);
        }
        p.frames(20);
        let r = rect(&p, Cell::Row(last));
        assert!(r.y >= 0.0 && r.bottom() <= h / density, "{w}x{h} {r:?}");
    }
}

#[test]
fn coming_back_from_a_field_keeps_the_form_where_it_was() {
    for at in [PHONES[3], PHONES[4]] {
        let (w, h, _, _) = at;
        let mut p = open(at, "keep", found_one());
        tap(&mut p, Cell::Row(2));
        let field = row_of(&p, Row::Field("url"));
        let top = rect(&p, field);
        let x = w / 2.0;
        p.pan((x, h * 0.8), (x, h * 0.6));
        let before = show(&mut p, field);
        assert!(before.y < top.y, "{w}x{h} the form scrolled");
        p.frames(40);
        assert_eq!(rect(&p, field), before, "{w}x{h} the form is at rest");
        tap(&mut p, field);
        assert!(
            matches!(stage(&p), Stage::Keyboard { .. }),
            "{:?}",
            stage(&p)
        );
        swipe_back(&mut p);
        p.frames(20);
        let after = rect(&p, field);
        assert!(
            (after.y - before.y).abs() < 1.0,
            "{w}x{h} {before:?} {after:?}"
        );
    }
}

#[test]
fn a_password_sign_in_is_typed_on_the_system_keyboard() {
    for at in [PHONES[0], PHONES[4]] {
        let (w, h, _, _) = at;
        let mut p = open(at, "password", found_one());
        tap(&mut p, Cell::Row(2));
        let url = row_of(&p, Row::Field("url"));
        tap(&mut p, url);
        type_on_ime(&mut p, "http://192.168.1.20:8096");
        tap(&mut p, Cell::Done);
        let sign_in = row_of(&p, Row::SignIn);
        tap(&mut p, sign_in);
        assert!(!targets(&p).iter().any(|(c, _)| *c == Cell::Reveal));
        type_on_ime(&mut p, "ada");
        tap(&mut p, Cell::Done);
        assert!(p.app.ime_wanted(), "{w}x{h} the password step");
        type_on_ime(&mut p, "pw");
        assert!(
            !text_boxes(&mut p).iter().any(|(t, ..)| t == "pw"),
            "{w}x{h} the password is masked"
        );
        tap(&mut p, Cell::Reveal);
        assert!(
            text_boxes(&mut p).iter().any(|(t, ..)| t == "pw"),
            "{w}x{h} Show reveals it"
        );
        p.app.input(Event::Ime(Ime::Submit));
        p.frames(3);
        until(&mut p, "the sign in", |p| {
            p.app
                .setup_editor()
                .is_some_and(|e| e.signed_in.as_deref() == Some("ada"))
        });
    }
}

#[test]
fn the_quick_connect_code_is_readable_and_a_swipe_cancels_it() {
    for at in [PHONES[0], PHONES[3], PHONES[4]] {
        let (w, h, _, _) = at;
        let jelly = found_one();
        *jelly.approve_after_polls.lock().unwrap() = u32::MAX;
        let mut p = open(at, "quick", jelly);
        tap(&mut p, Cell::Row(2));
        let url = row_of(&p, Row::Field("url"));
        tap(&mut p, url);
        type_on_ime(&mut p, "http://192.168.1.20:8096");
        tap(&mut p, Cell::Done);
        let quick = row_of(&p, Row::QuickConnect);
        tap(&mut p, quick);
        until(&mut p, "the code", |p| {
            matches!(stage(p), Stage::QuickConnect { code: Some(_), .. })
        });
        assert!(rect(&p, Cell::Row(0)).h >= MIN_TOUCH_DP);
        assert_readable(&mut p, &format!("quick connect {w}x{h}"));
        p.still("phone_sources_quick");
        swipe_back(&mut p);
        assert!(matches!(stage(&p), Stage::Form { .. }), "{:?}", stage(&p));
    }
}

#[test]
fn the_folder_browser_is_a_column_of_touch_rows() {
    for at in [PHONES[0], PHONES[3], PHONES[4]] {
        let (w, h, density, safe) = at;
        let dir = temp(&format!("folder-{w}x{h}"));
        std::fs::create_dir_all(dir.join("A folder with a rather long name for a phone")).unwrap();
        let mut p = Phone::new(w, h, density, safe);
        p.app.open_add_source();
        p.frames(8);
        let ed = p.app.sources_editor().unwrap();
        let folder = ed
            .pick_items()
            .iter()
            .position(|i| matches!(i, PickItem::Type(t) if ed.types()[*t].kind == "local_folder"))
            .unwrap();
        tap(&mut p, Cell::Row(folder));
        let ed = p.app.sources_editor_mut().unwrap();
        ed.values
            .insert("path".into(), dir.to_string_lossy().into());
        let at_path = ed
            .rows()
            .iter()
            .position(|r| r.row == Row::Field("path"))
            .unwrap();
        tap(&mut p, Cell::Row(at_path));
        let ed = p.app.sources_editor().unwrap();
        assert!(matches!(ed.stage, Stage::Folder { .. }), "{:?}", ed.stage);
        for (cell, r) in targets(&p) {
            assert!(r.h >= MIN_TOUCH_DP, "{w}x{h} {cell:?} {r:?}");
        }
        assert_readable(&mut p, &format!("folder {w}x{h}"));
        p.still("phone_sources_folder");
        swipe_back(&mut p);
        let ed = p.app.sources_editor().unwrap();
        assert!(matches!(ed.stage, Stage::Form { .. }), "{:?}", ed.stage);
    }
}

#[test]
fn keys_on_the_phone_entry_screen_press_its_buttons_not_a_hidden_keyboard() {
    use glass_bench_core::focus::Key;
    for at in [PHONES[0], PHONES[3]] {
        let mut p = open(at, "keys", found_one());
        tap(&mut p, Cell::Row(2));
        let name = row_of(&p, Row::Field("name"));
        tap(&mut p, name);
        p.app.press(Key::Right);
        p.app.press(Key::Select);
        p.frames(8);
        assert!(matches!(stage(&p), Stage::Form { .. }), "{:?}", stage(&p));
        assert_eq!(
            p.app
                .setup_editor()
                .unwrap()
                .values
                .get("name")
                .map(String::as_str),
            Some("Fake Jellyfin")
        );
        let url = row_of(&p, Row::Field("url"));
        tap(&mut p, url);
        type_on_ime(&mut p, "http://192.168.1.20:8096");
        p.app.press(Key::Select);
        p.frames(8);
        let sign_in = row_of(&p, Row::SignIn);
        tap(&mut p, sign_in);
        type_on_ime(&mut p, "ada");
        p.app.press(Key::Select);
        p.frames(8);
        type_on_ime(&mut p, "pw");
        p.app.press(Key::Up);
        p.app.press(Key::Select);
        assert!(
            text_boxes(&mut p).iter().any(|(t, ..)| t == "pw"),
            "Up then Select shows the password"
        );
    }
}

#[test]
fn a_tv_sized_screen_keeps_the_grid() {
    for (w, h) in [(1280.0, 800.0), (1920.0, 1080.0)] {
        let mut p = open((w, h, 1.0, [0.0; 4]), "tv", found_one());
        assert!(
            p.app.source_ui().unwrap().phone_targets().is_empty(),
            "{w}x{h}"
        );
        p.still("tv_sources_pick");
    }
}
