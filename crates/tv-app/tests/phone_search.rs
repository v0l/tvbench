#[path = "common/phone.rs"]
mod phone;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Event, Ime, TouchPhase};
use glass_bench_core::scale::MIN_TOUCH_DP;
use glass_bench_core::text_field::TextState;
use glass_bench_core::text_focus::KeyboardHint;
use phone::{PHONES, Phone};
use tv_app::nav::Destination;
use tv_app::scenes::violations;

const MANY: f32 = 40.0;
const TITLE_SIZE: f32 = 14.0;

fn open(at: (f32, f32, f32, [f32; 4])) -> Phone {
    let (w, h, density, safe) = at;
    let mut p = Phone::new(w, h, density, safe);
    p.app.open_tab(Destination::Search.index());
    p.frames(4);
    p
}

fn targets(p: &Phone) -> Vec<(tv_app::view_search::Cell, Rect)> {
    p.app
        .phone_search()
        .expect("phone search")
        .phone_targets()
        .to_vec()
}

fn field(p: &Phone) -> Rect {
    p.app
        .phone_search()
        .expect("phone search")
        .phone_field()
        .unwrap()
}

fn cards(p: &Phone) -> Vec<Rect> {
    targets(p)
        .into_iter()
        .filter_map(|(c, r)| match c {
            tv_app::view_search::Cell::Item(_) => Some(r),
            _ => None,
        })
        .collect()
}

fn search(p: &mut Phone, query: &str) {
    p.app.type_text(query);
    p.frames(10);
    p.app.wait_loaded();
    p.frames(4);
}

#[test]
fn the_ime_is_asked_for_on_a_phone_and_not_on_a_tv() {
    for at in [PHONES[0], PHONES[1], PHONES[2]] {
        let p = open(at);
        assert!(p.app.ime_wanted(), "{}x{} wants the ime", at.0, at.1);
        let area = p.app.ime_area().expect("the ime cursor area");
        let f = field(&p);
        assert!(area.w > 0.0 && area.h > 0.0, "{area:?}");
        assert!((area.h - f.h * at.2).abs() < 1.0, "{area:?} vs {f:?}");
    }
    for (w, h) in [(1280.0, 800.0), (1920.0, 1080.0)] {
        let mut p = Phone::new(w, h, 1.0, [0.0; 4]);
        p.app.open_tab(Destination::Search.index());
        p.frames(4);
        assert!(p.app.phone_search().is_none(), "{w}x{h}");
        assert!(!p.app.ime_wanted(), "{w}x{h} must keep the in-app osk");
    }
}

#[test]
fn the_search_field_is_full_width_and_touch_sized() {
    for (w, h, density, safe) in PHONES {
        let p = open((w, h, density, safe));
        let r = field(&p);
        let dw = w / density;
        let column = dw - safe[0] - safe[2] - 32.0;
        assert!(
            (r.w - column).abs() <= 1.0,
            "{w}x{h}: the field {r:?} is not the column {column}"
        );
        assert!(r.h >= MIN_TOUCH_DP, "{w}x{h}: the field {r:?} is short");
        assert!(
            r.y >= safe[1],
            "{w}x{h}: the field {r:?} under the status bar"
        );
        assert!(
            r.bottom() < h / density,
            "{w}x{h}: the field {r:?} off screen"
        );
    }
}

#[test]
fn results_are_readable_cards_that_scroll_by_touch() {
    for at in [PHONES[0], PHONES[1]] {
        let (w, h, density, safe) = at;
        let mut p = open(at);
        search(&mut p, "Shelf");
        let all = cards(&p);
        assert!(all.len() >= 12, "{w}x{h}: only {} results", all.len());
        let first = all[0];
        assert!(first.w >= 120.0, "{w}x{h}: card {first:?} too narrow");
        assert!((first.h / first.w - 1.5).abs() < 0.05, "{w}x{h}: {first:?}");
        let below = all.iter().filter(|r| r.y > first.y).count();
        assert!(below > 0, "{w}x{h}: no second row of results");
        let dw = w / density;
        let dh = h / density;
        assert!(first.x >= safe[0] - 0.5 && first.right() <= dw - safe[2] + 0.5);
        assert!(first.y >= safe[1], "{w}x{h}: {first:?}");
        assert!(
            first.bottom() + TITLE_SIZE * 2.0 <= dh,
            "{w}x{h}: {first:?}"
        );

        let first_below = all
            .iter()
            .position(|r| r.y >= dh)
            .expect("a card below the fold");
        p.drag((dw * 0.5, dh * 0.75), (dw * 0.5, dh * 0.25));
        p.frames(30);
        let moved = cards(&p);
        assert!(
            moved[0].y < first.y - 200.0,
            "{w}x{h}: drag moved the results {first:?} -> {:?}",
            moved[0]
        );
        assert!(
            moved[first_below].y < dh,
            "{w}x{h}: the card below the fold did not come up: {:?}",
            moved[first_below]
        );
        assert_eq!(
            p.app.screen_name(),
            "search",
            "{w}x{h}: a drag left the screen"
        );
    }
}

#[test]
fn the_last_result_is_reachable_by_dragging_to_the_end() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open((w, h, density, safe));
    search(&mut p, "Shelf");
    let total = cards(&p).len();
    for _ in 0..12 {
        p.drag((w * 0.5, h * 0.75), (w * 0.5, h * 0.2));
        p.frames(20);
    }
    let last = p
        .app
        .phone_search()
        .unwrap()
        .phone_card(total - 1)
        .expect("the last card");
    assert!(last.bottom() <= h - safe[3], "{last:?}");
    assert!(last.y > 0.0, "{last:?}");
}

#[test]
fn a_tap_on_a_result_opens_details_and_back_returns_to_search() {
    for at in [PHONES[0], PHONES[2]] {
        let mut p = open(at);
        search(&mut p, "Shelf");
        let first = cards(&p)[0];
        p.tap_rect(first);
        p.frames(20);
        assert_eq!(p.app.details_open(), 1, "{}x{}", at.0, at.1);
        p.app.back_pressed();
        p.frames(10);
        assert_eq!(p.app.details_open(), 0, "{}x{}", at.0, at.1);
        assert_eq!(p.app.screen_name(), "search", "{}x{}", at.0, at.1);
    }
}

#[test]
fn back_closes_the_keyboard_before_leaving_search() {
    for at in [PHONES[0], PHONES[2]] {
        let (w, h, _, _) = at;
        let mut p = open(at);
        assert!(p.app.ime_wanted(), "{}x{}", w, h);
        p.app.back_pressed();
        p.frames(3);
        assert!(!p.app.ime_wanted(), "{}x{}: back closes the keyboard", w, h);
        assert_eq!(p.app.screen_name(), "search", "{}x{}", w, h);
        for _ in 0..1 {
            if p.app.screen_name() != "search" {
                break;
            }
            p.app.back_pressed();
            p.frames(3);
        }
        assert_ne!(
            p.app.screen_name(),
            "search",
            "{}x{}: back leaves search",
            w,
            h
        );
    }
}

#[test]
fn a_tap_on_the_field_brings_the_keyboard_back() {
    let mut p = open(PHONES[0]);
    p.app.back_pressed();
    p.frames(3);
    assert!(!p.app.ime_wanted());
    let f = field(&p);
    let (x, y) = f.center();
    p.touch(TouchPhase::Started, x, y);
    p.touch(TouchPhase::Ended, x, y);
    p.frames(3);
    assert!(
        p.app.ime_wanted(),
        "a tap on the field reopens the keyboard"
    );
    assert!(p.app.take_ime_show(), "the tap asks the keyboard to show");
    assert!(!p.app.take_ime_show());
}

#[test]
fn there_is_no_letter_keys_grid_on_a_phone() {
    let p = open(PHONES[0]);
    let t = targets(&p);
    assert!(
        t.iter()
            .all(|(c, _)| *c == tv_app::view_search::Cell::Field),
        "empty search draws no cards: {:?}",
        t.len()
    );
    assert_eq!(p.app.search_results().len(), 0);
}

#[test]
fn a_tv_sized_window_keeps_the_tv_search_with_its_letter_keys() {
    for (w, h) in [(1280.0, 800.0), (1920.0, 1080.0)] {
        let mut p = Phone::new(w, h, 1.0, [0.0; 4]);
        p.app.open_tab(Destination::Search.index());
        p.frames(4);
        assert!(p.app.phone_search().is_none(), "{w}x{h}");
        assert!(p.app.slot_rect(0, 0).is_some(), "{w}x{h}: the letter row");
        p.app.press(Key::Down);
        p.frames(3);
        assert_eq!(p.app.focused(), Some((1, 0)), "{w}x{h}");
    }
}

#[test]
fn many_results_leave_a_scrollable_page_on_the_smallest_phone() {
    let (w, h, density, safe) = PHONES[4];
    let mut p = open((w, h, density, safe));
    search(&mut p, "Shelf");
    let all = cards(&p);
    assert!(all.len() >= MANY as usize / 4, "{} cards", all.len());
    assert!(all[0].w >= MIN_TOUCH_DP, "{all:?}");
    assert!(all[0].y + all[0].h <= h, "{all:?}");
}

fn still(p: &mut Phone, name: &str) {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    for _ in 0..6 {
        p.frames(1);
    }
    p.st.begin_frame(1.0 / 60.0);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    p.st.r.render(&painter).unwrap();
    let (fw, fh, rgba) = p.st.r.read_rgba().unwrap();
    let path = std::path::Path::new(&dir).join(format!("{name}_{}x{}.png", p.w, p.h));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}

#[test]
fn write_stills_of_the_phone_search_screen() {
    for at in [PHONES[0], PHONES[1], PHONES[2], PHONES[3]] {
        let (w, h, density, _) = at;
        let mut p = open(at);
        still(&mut p, "phone_search_empty");
        search(&mut p, "Shelf");
        still(&mut p, "phone_search_results");
        p.drag(
            (w / density * 0.5, h / density * 0.75),
            (w / density * 0.5, h / density * 0.25),
        );
        p.frames(30);
        still(&mut p, "phone_search_scrolled");
    }
    let mut tv = Phone::new(1280.0, 800.0, 1.0, [0.0; 4]);
    tv.app.open_tab(Destination::Search.index());
    tv.frames(4);
    search(&mut tv, "Shelf");
    still(&mut tv, "tv_search_results");
    assert!(tv.app.phone_search().is_none());
    assert!(!tv.app.ime_wanted());
}

#[test]
fn phone_search_stills_are_free_of_layout_violations() {
    let mut p = open(PHONES[0]);
    search(&mut p, "Shelf");
    p.frames(6);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    let boxes = p.st.r.measured_text_boxes(&painter);
    let v = violations(&boxes, p.w, p.h, p.h);
    assert!(v.is_empty(), "{v:#?}");
}

#[test]
fn the_focused_field_and_card_have_a_visible_focus_state() {
    let mut p = open(PHONES[0]);
    search(&mut p, "Shelf");
    p.app.focus_slot(0, 0);
    p.frames(3);
    let f = field(&p);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    let k = PHONES[0].2;
    let (fx, fy) = (f.x * k, f.y * k);
    let ring = painter.items.iter().any(|i| match i {
        glass_bench_render::Item::Quad(q, _) if q.misc[2] == glass_bench_paint::KIND_RING => {
            q.rect[0] <= fx && q.rect[1] <= fy && q.rect[0] + q.rect[2] >= fx + f.w * k
        }
        _ => false,
    });
    assert!(ring, "no focus ring around the field {f:?}");
}

#[test]
fn the_system_keyboard_text_reaches_the_search_field() {
    let mut p = open(PHONES[0]);
    let composed = TextState {
        text: "shelf".into(),
        anchor: 5,
        caret: 5,
        marked: Some((0, 5)),
    };
    p.app.input(Event::Ime(Ime::Replace(composed)));
    p.frames(3);
    assert_eq!(p.app.search_query(), "shelf");
    let committed = TextState {
        text: "shelf".into(),
        anchor: 5,
        caret: 5,
        marked: None,
    };
    p.app.input(Event::Ime(Ime::Replace(committed.clone())));
    p.frames(3);
    assert_eq!(p.app.search_query(), "shelf");
    assert_eq!(p.app.ime_field(), Some((KeyboardHint::Text, committed)));
    p.app.wait_loaded();
    p.frames(4);
    assert!(!p.app.search_results().is_empty());
}

#[test]
fn the_field_state_sent_to_the_keyboard_follows_our_own_edits() {
    let mut p = open(PHONES[0]);
    let typed = TextState {
        text: "shelf".into(),
        anchor: 5,
        caret: 5,
        marked: None,
    };
    p.app.input(Event::Ime(Ime::Replace(typed)));
    p.frames(3);
    let before = p
        .app
        .ime_field()
        .expect("the field while the keyboard is up");
    assert_eq!(before.1.text, "shelf");
    p.app.backspace();
    p.frames(3);
    let after = p
        .app
        .ime_field()
        .expect("the field while the keyboard is up");
    assert_eq!(after.1.text, "shel");
    assert_eq!(after.1.caret, 4);
    assert_ne!(before, after);
    p.app.back_pressed();
    p.frames(3);
    assert_eq!(p.app.ime_field(), None);
}

#[test]
fn the_focused_field_is_visible_to_the_contrast_audit() {
    use glass_bench_check::{Screen, audit_states};
    use glass_bench_core::Scale;
    let mut p = open(PHONES[0]);
    search(&mut p, "Shelf");
    p.app.focus_slot(0, 0);
    p.frames(3);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    let factor = tv_app::layout::Layout::new(p.w, p.h, 0).scale;
    let scale = Scale {
        factor,
        width_dp: p.w / factor,
        height_dp: p.h / factor,
    };
    let screen = Screen::new(&painter, scale)
        .base(tv_app::ui::ink())
        .controls(p.app.controls());
    let report = audit_states(&mut p.st.r, &painter, &screen);
    assert!(report.is_clean(), "{}", report.message());
    let ratios = screen.state_ratios(&painter);
    let field = ratios
        .iter()
        .find(|(c, _)| c.label == "0,0")
        .expect("the field control");
    assert!(field.0.state.has_cursor(), "{:?}", field.0.state);
    assert!(field.1 >= 3.0, "the focused field is {:.2}:1", field.1);
}
