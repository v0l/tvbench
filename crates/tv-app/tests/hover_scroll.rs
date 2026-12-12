use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::focus::Key;
use tv_core::geom::Rect;
use tv_core::input::{Event, KeyName, Mods, Point};
use tv_core::media::MediaId;

const T0: i64 = 1_800_000_000;
const W: f32 = 1280.0;
const H: f32 = 720.0;

mod common;

fn stage() -> Stage {
    common::begin()
}

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
}

fn channels(n: usize) -> Vec<EpgChannel> {
    (1..=n)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("demo", format!("channel-{i}")),
                i as u32,
                &format!("Channel {i}"),
            );
            let mut t = T0 - 3600;
            while t < T0 + 86400 {
                c.events.push(EpgEvent::new(t, t + 1800, &format!("Programme {i} {t}")));
                t += 1800;
            }
            c.guide_loaded = true;
            c
        })
        .collect()
}

fn live() -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(EpgModel::new(channels(200), T0 + 600, 3 * 3600));
    a.settle(0.3);
    a
}

fn stress_on(d: Destination) -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn app_for(name: &str) -> App {
    match name {
        "live" => live(),
        "library" => stress_on(Destination::Library),
        "movies" => stress_on(Destination::Movies),
        "shows" => stress_on(Destination::Shows),
        "settings" => {
            let mut a = App::new();
            a.wait_loaded();
            a.open_tab(Destination::Settings.index());
            a.wait_loaded();
            a.settle(0.5);
            a
        }
        "settings_long" => {
            let mut a = App::new();
            a.wait_loaded();
            a.open_tab(Destination::Settings.index());
            a.wait_loaded();
            a.settle(0.5);
            a.press(Key::Back);
            a.press(Key::Down);
            a.press(Key::Down);
            a.press(Key::Select);
            a.settle(0.5);
            a
        }
        _ => {
            let mut a = App::stress();
            a.wait_loaded();
            a.open_tab(Destination::Search.index());
            a.wait_loaded();
            a.settle(0.3);
            for c in "a".chars() {
                a.input(Event::Text(c.to_string()));
            }
            a.settle(1.5);
            a
        }
    }
}

const HOVER_SCREENS: [&str; 6] = ["live", "library", "movies", "shows", "settings", "search"];

fn snapshot(a: &App) -> Vec<((usize, usize), Rect)> {
    a.focus_cells()
        .into_iter()
        .filter_map(|(r, c)| a.slot_rect(r, c).map(|rect| ((r, c), rect)))
        .collect()
}

fn move_to(a: &mut App, p: Point) {
    a.input(Event::PointerMoved(p));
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
}

fn wheel(a: &mut App, dy: f32) {
    a.input(Event::Wheel {
        dx: 0.0,
        dy,
        lines: true,
        mods: Mods::default(),
    });
}

fn lower_cells(a: &App, h: f32) -> Vec<(usize, usize)> {
    a.focus_cells()
        .into_iter()
        .filter(|(r, c)| {
            *r < tv_app::view_settings::COLUMN_BASE
                && a.slot_center(*r, *c)
                .is_some_and(|p| p.y > h * 0.3 && p.y < h * 0.95 && p.x > 0.0)
        })
        .collect()
}

fn unmoved(before: &[((usize, usize), Rect)], a: &App) -> Result<(), String> {
    for ((r, c), rect) in before {
        if let Some(now) = a.slot_rect(*r, *c)
            && ((now.y - rect.y).abs() > 0.5 || (now.x - rect.x).abs() > 0.5)
        {
            return Err(format!("cell {r},{c} moved from {rect:?} to {now:?}"));
        }
    }
    Ok(())
}

#[test]
fn moving_the_pointer_over_the_rows_never_scrolls_any_screen() {
    let mut st = stage();
    for name in HOVER_SCREENS {
        let mut a = app_for(name);
        common::rested(&mut a, &mut st, W, H);
        let before = snapshot(&a);
        assert!(!before.is_empty(), "{name}: nothing drawn");
        let cells = lower_cells(&a, H);
        assert!(!cells.is_empty(), "{name}: no row below the anchor line");
        for (r, c) in cells.iter().cycle().take(30) {
            let p = a.slot_center(*r, *c).unwrap();
            move_to(&mut a, p);
            frames(&mut a, &mut st, W, H, 8);
            if let Err(e) = unmoved(&before, &a) {
                panic!("{name}: pointer move scrolled: {e}");
            }
        }
        frames(&mut a, &mut st, W, H, 90);
        if let Err(e) = unmoved(&before, &a) {
            panic!("{name}: a still pointer kept scrolling: {e}");
        }
    }
}

#[test]
fn a_still_pointer_over_a_long_live_list_holds_the_offset() {
    let mut st = stage();
    let mut a = live();
    common::rested(&mut a, &mut st, W, H);
    let cells = lower_cells(&a, H);
    let (r, c) = cells[cells.len() / 2];
    let p = a.slot_center(r, c).unwrap();
    move_to(&mut a, p);
    frames(&mut a, &mut st, W, H, 2);
    let held = a.live_view().unwrap().scroll_offset();
    for _ in 0..120 {
        frames(&mut a, &mut st, W, H, 1);
        assert_eq!(a.live_view().unwrap().scroll_offset(), held);
    }
}

#[test]
fn a_kept_offset_is_clamped_when_the_settings_page_changes_to_a_shorter_one() {
    let mut st = stage();
    let mut a = app_for("settings_long");
    common::rested(&mut a, &mut st, W, H);
    for _ in 0..40 {
        wheel(&mut a, -5.0);
        frames(&mut a, &mut st, W, H, 2);
    }
    frames(&mut a, &mut st, W, H, 60);
    let long_end = a.settings_view().unwrap().scroll_offset();
    assert!(long_end > 0.0, "the long page scrolled");
    a.press(Key::Back);
    a.settle(0.5);
    frames(&mut a, &mut st, W, H, 30);
    for _ in 0..4 {
        a.press(Key::Down);
    }
    a.press(Key::Select);
    a.settle(0.5);
    frames(&mut a, &mut st, W, H, 60);
    let v = a.settings_view().unwrap();
    assert!(
        v.scroll_offset() < long_end,
        "the offset {} of the long page was kept on a different page",
        v.scroll_offset()
    );
    let cells = snapshot(&a);
    assert!(
        cells.iter().any(|(_, r)| r.bottom() > 0.0 && r.y < H),
        "no row on screen after switching page"
    );
}

#[test]
fn the_wheel_never_scrolls_past_either_end_on_any_list() {
    let mut st = stage();
    for name in ["live", "library", "movies", "settings_long", "search"] {
        let mut a = app_for(name);
        common::rested(&mut a, &mut st, W, H);
        let top = snapshot(&a);
        for _ in 0..40 {
            wheel(&mut a, 5.0);
            frames(&mut a, &mut st, W, H, 2);
        }
        frames(&mut a, &mut st, W, H, 60);
        if let Err(e) = unmoved(&top, &a) {
            panic!("{name}: wheel up at the top moved the list: {e}");
        }
        for _ in 0..200 {
            wheel(&mut a, -5.0);
            frames(&mut a, &mut st, W, H, 1);
        }
        frames(&mut a, &mut st, W, H, 90);
        let end = snapshot(&a);
        let painted = {
            st.begin_frame(1.0 / 60.0);
            let p = a.paint(&mut st, W, H);
            p.text_boxes()
                .iter()
                .filter(|(_, x, y, _, h)| *x > 320.0 && *y > 130.0 && *y + *h <= H + 1.0)
                .count()
        };
        assert!(painted > 0, "{name}: the wheel scrolled every row off the screen");
        for _ in 0..40 {
            wheel(&mut a, -5.0);
        }
        frames(&mut a, &mut st, W, H, 90);
        if let Err(e) = unmoved(&end, &a) {
            panic!("{name}: wheel past the end moved the list: {e}");
        }
    }
}

#[test]
fn wheel_then_pointer_then_click_then_keys_on_the_live_list() {
    let mut st = stage();
    let mut a = live();
    common::rested(&mut a, &mut st, W, H);
    let start = a.live_view().unwrap().scroll_offset();
    assert_eq!(start, 0.0);

    wheel(&mut a, -3.0);
    frames(&mut a, &mut st, W, H, 60);
    let wheeled = a.live_view().unwrap().scroll_offset();
    assert!(wheeled > 0.0, "wheel down scrolls the list");
    frames(&mut a, &mut st, W, H, 60);
    assert_eq!(a.live_view().unwrap().scroll_offset(), wheeled, "and it stops");

    let cells = lower_cells(&a, H);
    let mut seen = Vec::new();
    for (r, c) in cells.iter().take(6) {
        let p = a.slot_center(*r, *c).unwrap();
        move_to(&mut a, p);
        frames(&mut a, &mut st, W, H, 6);
        seen.push(a.focused());
        assert_eq!(a.live_view().unwrap().scroll_offset(), wheeled);
    }
    seen.dedup();
    assert!(seen.len() > 1, "the highlight follows the pointer: {seen:?}");

    let (r, c) = cells[0];
    let p = a.slot_center(r, c).unwrap();
    a.input(Event::PointerMoved(p));
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: tv_core::input::Button::Left,
            down,
        });
    }
    frames(&mut a, &mut st, W, H, 60);
    assert_eq!(a.live_view().unwrap().scroll_offset(), wheeled, "a click does not recentre");
    let clicked = a.live_view().unwrap().model.focus_row();

    key(&mut a, KeyName::Down);
    frames(&mut a, &mut st, W, H, 60);
    assert_eq!(a.live_view().unwrap().model.focus_row(), clicked + 1);
    key(&mut a, KeyName::Up);
    key(&mut a, KeyName::Up);
    frames(&mut a, &mut st, W, H, 60);
    assert_eq!(a.live_view().unwrap().model.focus_row(), clicked - 1);
    let _ = Key::Down;
}

fn click(a: &mut App) {
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: tv_core::input::Button::Left,
            down,
        });
    }
}

fn shift_between(before: &[((usize, usize), Rect)], a: &App, name: &str) -> f32 {
    let mut shifts = Vec::new();
    for ((r, c), rect) in before {
        if let Some(now) = a.slot_rect(*r, *c) {
            shifts.push(rect.y - now.y);
        }
    }
    assert!(!shifts.is_empty(), "{name}: no cell stayed drawn");
    shifts.iter().cloned().fold(0.0, f32::max)
}

fn journey(name: &str) {
    journey_at(name, W, H);
}

fn journey_at(name: &str, w: f32, h: f32) {
    let mut st = stage();
    let mut a = app_for(name);
    common::rested(&mut a, &mut st, w, h);
    let start = snapshot(&a);
    assert!(!start.is_empty(), "{name}: nothing drawn");

    wheel(&mut a, -1.0);
    frames(&mut a, &mut st, w, h, 60);
    let wheeled = snapshot(&a);
    let moved = shift_between(&start, &a, name);
    assert!(moved > 1.0, "{name}: wheel down scrolls by {moved}");
    frames(&mut a, &mut st, w, h, 60);
    assert!(unmoved(&wheeled, &a).is_ok(), "{name}: the wheel offset keeps drifting");

    let cells = lower_cells(&a, h);
    assert!(cells.len() > 1, "{name}: no rows under the pointer after the wheel: {:?}", snapshot(&a));
    for (r, c) in cells.iter().take(6) {
        let p = a.slot_center(*r, *c).unwrap();
        move_to(&mut a, p);
        frames(&mut a, &mut st, w, h, 6);
        if let Err(e) = unmoved(&wheeled, &a) {
            panic!("{name}: pointer move scrolled: {e}");
        }
    }

    let (r, c) = *cells
        .iter()
        .find(|(r, _)| name != "search" || *r >= tv_app::view_search::KEY_ROWS)
        .expect("a result cell under the pointer");
    let at = a.slot_rect(r, c).unwrap();
    let p = a.slot_center(r, c).unwrap();
    move_to(&mut a, p);
    click(&mut a);
    frames(&mut a, &mut st, w, h, 60);
    while a.details_open() > 0 {
        a.press(Key::Back);
        frames(&mut a, &mut st, w, h, 60);
    }
    let now = a.slot_rect(r, c).unwrap_or(at);
    assert!(
        (now.y - at.y).abs() < 0.5,
        "{name}: a click recentred the list, {at:?} became {now:?}"
    );
    assert_eq!(a.focused(), Some((r, c)), "{name}: click focuses the clicked cell");

    let (forward, back) = if name == "search" {
        (Key::Right, Key::Left)
    } else {
        (Key::Down, Key::Up)
    };
    a.press(forward);
    frames(&mut a, &mut st, w, h, 30);
    let below = a.focused().unwrap();
    assert_ne!(below, (r, c), "{name}: a key moves from the clicked cell");
    a.press(back);
    frames(&mut a, &mut st, w, h, 30);
    assert_eq!(a.focused(), Some((r, c)), "{name}: Up returns to the clicked cell");
}

#[test]
fn library_wheel_pointer_click_keys_journey() {
    journey("library");
}

#[test]
fn movies_wheel_pointer_click_keys_journey() {
    journey("movies");
}

#[test]
fn shows_wheel_pointer_click_keys_journey() {
    journey("shows");
}

#[test]
fn settings_wheel_pointer_click_keys_journey() {
    journey_at("settings_long", 1280.0, 300.0);
}

#[test]
fn search_wheel_pointer_click_keys_journey() {
    journey_at("search", 1280.0, 720.0);
}
