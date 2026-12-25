use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Event, KeyName, Mods, Point, TouchPhase};
use glass_bench_render::Painter;
use tv_app::app::App;
use tv_app::live_rows::{LiveRows, Window};
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_app::ui;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;

const T0: i64 = 1_800_000_000;

mod common;

fn stage() -> Stage {
    common::begin()
}

fn channel() -> EpgChannel {
    let mut c = EpgChannel::new(MediaId::new("tuner", "7"), 7, "Zebra One");
    c.guide_loaded = true;
    c.events = vec![EpgEvent::new(0, 3600, "Morning Show")];
    c
}

fn corner_luma(st: &mut Stage, pointer: bool, focused: bool) -> f32 {
    ui::set_pointer_mode(pointer);
    let m = EpgModel::new(vec![channel()], 100, 3 * 3600);
    let area = Rect::new(100.0, 250.0, 1000.0, 110.0);
    let mut p = Painter::new(1280.0, 720.0);
    p.fill(Rect::new(0.0, 0.0, 1280.0, 720.0), 0.0, ui::ink());
    let mut rows = LiveRows::default();
    let win = Window {
        first: 0,
        end: 1,
        offset: 0.0,
        row_h: 110.0,
        gap: 0.0,
        focus: focused.then_some(0),
        current: None,
        reduced: true,
    };
    for _ in 0..3 {
        rows.step(1.0 / 60.0);
        rows.list_rows(&mut Painter::new(1280.0, 720.0), area, &m, 100, false, &win);
    }
    rows.list_rows(&mut p, area, &m, 100, false, &win);
    st.begin_frame(1.0 / 60.0);
    st.r.render(&p).unwrap();
    let (w, _, rgba) = st.r.read_rgba().unwrap();
    ui::set_pointer_mode(false);
    let i = ((300 * w as usize) + 700) * 4;
    rgba[i] as f32 + rgba[i + 1] as f32 + rgba[i + 2] as f32
}

#[test]
fn a_hovered_row_draws_lighter_than_the_keyboard_focus_pill_and_brighter_than_rest() {
    let mut st = stage();
    let rest = corner_luma(&mut st, true, false);
    let hover = corner_luma(&mut st, true, true);
    let keyed = corner_luma(&mut st, false, true);
    assert!(
        hover > rest + 6.0,
        "hover {hover} is brighter than rest {rest}"
    );
    assert!(
        keyed > hover + 60.0,
        "keyboard focus {keyed} is fuller than hover {hover}"
    );
}

#[test]
fn a_given_guide_is_never_refreshed_from_the_provider_however_long_it_sits_idle() {
    let mut st = stage();
    let mut a = live_app();
    frames(&mut a, &mut st, 1280.0, 720.0, 1);
    let drawn = a.focus_cells();
    for frame in 0..60 * 60 {
        a.step(1.0 / 60.0);
        assert!(
            !a.live_view().unwrap().is_refreshing(),
            "a refresh started after {} s",
            frame / 60
        );
    }
    frames(&mut a, &mut st, 1280.0, 720.0, 1);
    assert_eq!(a.focus_cells(), drawn);
}

#[test]
fn the_hover_fill_is_derived_from_the_rest_value() {
    let rest = 0.08;
    let hover = ui::hover_fill(rest);
    assert!(hover > rest);
    assert!(hover < ui::skin().theme.focus.fill);
    assert_eq!(ui::pill_alpha(rest, false), rest);
}

fn live_app() -> App {
    let chans: Vec<EpgChannel> = (1..=40)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("demo", format!("channel-{i}")),
                i as u32,
                &format!("Channel {i}"),
            );
            let mut t = T0 - 3600;
            while t < T0 + 86400 {
                c.events
                    .push(EpgEvent::new(t, t + 1800, &format!("Programme {i} {t}")));
                t += 1800;
            }
            c.guide_loaded = true;
            c
        })
        .collect();
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(EpgModel::new(chans, T0 + 600, 3 * 3600));
    a.live_view_mut()
        .unwrap()
        .set_clock_offset(T0 + 600 - tv_app::view_details::now_secs());
    a.settle(0.3);
    a
}

fn tab(d: Destination, stress: bool) -> App {
    let mut a = if stress { App::stress() } else { App::new() };
    a.wait_loaded();
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn settings_rows_app() -> App {
    let mut a = tab(Destination::Settings, false);
    a.press(glass_bench_core::focus::Key::Back);
    a.press(glass_bench_core::focus::Key::Down);
    a.press(glass_bench_core::focus::Key::Down);
    a.press(glass_bench_core::focus::Key::Select);
    a.settle(0.5);
    a
}

fn home_app() -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn search_app() -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.search_for("the");
    a.wait_loaded();
    a.settle(1.0);
    a
}

fn details_app() -> App {
    let mut a = home_app();
    a.open_details(&MediaId::new("demo", "show-1"));
    a.settle(1.5);
    a
}

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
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

fn hover(a: &mut App, st: &mut Stage, w: f32, h: f32, cell: (usize, usize)) {
    let at = a
        .slot_center(cell.0, cell.1)
        .unwrap_or_else(|| panic!("cell {cell:?} not drawn, cells {:?}", a.focus_cells()));
    a.input(Event::PointerMoved(Point {
        x: at.x + 0.5,
        y: at.y,
    }));
    a.input(Event::PointerMoved(at));
    frames(a, st, w, h, 40);
}

fn mean_luma(st: &mut Stage, a: &mut App, w: f32, h: f32, cell: (usize, usize)) -> f32 {
    frames(a, st, w, h, 2);
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let s = tv_app::layout::Layout::new(w, h, 0).scale;
    let r = a
        .slot_rect(cell.0, cell.1)
        .unwrap_or_else(|| panic!("cell {cell:?} not drawn, cells {:?}", a.focus_cells()));
    let (x0, x1) = (
        (r.x * s).max(0.0) as usize,
        ((r.right() * s) as usize).min(fw as usize),
    );
    let (y0, y1) = (
        (r.y * s).max(0.0) as usize,
        ((r.bottom() * s) as usize).min(fh as usize),
    );
    let mut sum = 0.0_f32;
    let mut n = 0.0_f32;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * fw as usize + x) * 4;
            sum += rgba[i] as f32 + rgba[i + 1] as f32 + rgba[i + 2] as f32;
            n += 1.0;
        }
    }
    sum / n.max(1.0)
}

struct Case {
    name: &'static str,
    build: fn() -> App,
    size: (f32, f32),
    cell: (usize, usize),
    other: (usize, usize),
    there_and_back: (KeyName, KeyName),
    pill: bool,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "live grid block",
            build: live_app,
            size: (1280.0, 720.0),
            cell: (2, 2),
            other: (4, 2),
            there_and_back: (KeyName::Down, KeyName::Up),
            pill: true,
        },
        Case {
            name: "live list row",
            build: live_app,
            size: (390.0, 844.0),
            cell: (2, 0),
            other: (4, 0),
            there_and_back: (KeyName::Down, KeyName::Up),
            pill: true,
        },
        Case {
            name: "library chip",
            build: || tab(Destination::Library, true),
            size: (1280.0, 720.0),
            cell: (0, 1),
            other: (0, 0),
            there_and_back: (KeyName::Left, KeyName::Right),
            pill: true,
        },
        Case {
            name: "library card",
            build: || tab(Destination::Library, true),
            size: (1280.0, 720.0),
            cell: (1, 2),
            other: (1, 4),
            there_and_back: (KeyName::Right, KeyName::Left),
            pill: false,
        },
        Case {
            name: "settings row",
            build: settings_rows_app,
            size: (1280.0, 720.0),
            cell: (1, 0),
            other: (3, 0),
            there_and_back: (KeyName::Down, KeyName::Up),
            pill: true,
        },
        Case {
            name: "search card",
            build: search_app,
            size: (1280.0, 720.0),
            cell: (4, 1),
            other: (4, 3),
            there_and_back: (KeyName::Right, KeyName::Left),
            pill: false,
        },
        Case {
            name: "home rail card",
            build: home_app,
            size: (1280.0, 720.0),
            cell: (2, 1),
            other: (2, 3),
            there_and_back: (KeyName::Right, KeyName::Left),
            pill: false,
        },
        Case {
            name: "details button",
            build: details_app,
            size: (1280.0, 720.0),
            cell: (0, 0),
            other: (0, 1),
            there_and_back: (KeyName::Right, KeyName::Left),
            pill: true,
        },
    ]
}

#[test]
fn hover_is_lighter_than_keyboard_focus_and_brighter_than_rest_on_live_and_library() {
    hover_lighter_than_focus(&cases()[..4]);
}

#[test]
#[cfg_attr(windows, ignore = "over 60 s on Windows, issue 3346")]
fn hover_is_lighter_than_keyboard_focus_and_brighter_than_rest_on_settings_and_the_rest() {
    hover_lighter_than_focus(&cases()[4..]);
}

fn hover_lighter_than_focus(cases: &[Case]) {
    let mut st = stage();
    let mut failures = Vec::new();
    for case in cases {
        let (w, h) = case.size;
        let mut a = (case.build)();
        common::rested(&mut a, &mut st, w, h);
        hover(&mut a, &mut st, w, h, case.other);
        let rest = mean_luma(&mut st, &mut a, w, h, case.cell);
        hover(&mut a, &mut st, w, h, case.cell);
        let hovered = mean_luma(&mut st, &mut a, w, h, case.cell);
        let focus_cell = a.focused();
        key(&mut a, case.there_and_back.0);
        common::rested(&mut a, &mut st, w, h);
        key(&mut a, case.there_and_back.1);
        frames(&mut a, &mut st, w, h, 40);
        let keyed = mean_luma(&mut st, &mut a, w, h, case.cell);
        let line = format!(
            "{}: rest {rest:.1} hover {hovered:.1} keyboard {keyed:.1} focus {:?} then {:?}",
            case.name,
            focus_cell,
            a.focused()
        );
        println!("{line}");
        if focus_cell != a.focused() {
            failures.push(format!("{line}: keys did not return to the hovered cell"));
        }
        if hovered <= rest + 0.5 {
            failures.push(format!("{line}: hover is not brighter than rest"));
        }
        if (hovered - keyed).abs() < 0.5 && case.pill {
            failures.push(format!("{line}: hover looks the same as keyboard focus"));
        }
        if case.pill && hovered >= keyed {
            failures.push(format!(
                "{line}: hover is not lighter than the keyboard pill"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_pointer_leaving_drops_the_hover_pill_and_a_key_brings_back_the_full_one() {
    let mut st = stage();
    let (w, h) = (1280.0, 720.0);
    let mut a = tab(Destination::Library, true);
    common::rested(&mut a, &mut st, w, h);
    let cell = (0, 1);
    hover(&mut a, &mut st, w, h, (0, 0));
    let rest = mean_luma(&mut st, &mut a, w, h, cell);
    hover(&mut a, &mut st, w, h, cell);
    let hovered = mean_luma(&mut st, &mut a, w, h, cell);
    assert!(hovered > rest + 0.5);
    a.input(Event::PointerLeft);
    frames(&mut a, &mut st, w, h, 40);
    let gone = mean_luma(&mut st, &mut a, w, h, cell);
    assert!(
        gone < hovered - 0.5,
        "hover pill stays after the pointer leaves: {gone} vs {hovered}"
    );
    assert_eq!(a.focused(), Some(cell), "the focus cell is kept");
    key(&mut a, KeyName::Left);
    key(&mut a, KeyName::Right);
    frames(&mut a, &mut st, w, h, 40);
    let keyed = mean_luma(&mut st, &mut a, w, h, cell);
    assert!(
        keyed > hovered + 0.5,
        "keyboard focus pill is full again: {keyed} vs {hovered}"
    );
}

fn probe(st: &mut Stage, a: &mut App, w: f32, h: f32, cell: (usize, usize)) -> (usize, f32) {
    frames(a, st, w, h, 2);
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let s = tv_app::layout::Layout::new(w, h, 0).scale;
    let r = a
        .slot_rect(cell.0, cell.1)
        .unwrap_or_else(|| panic!("cell {cell:?} not drawn, cells {:?}", a.focus_cells()));
    let inner = Rect::new(r.x * s, r.y * s, r.w * s, r.h * s);
    let outer = inner.inflate(36.0 * s);
    let (mut ring, mut glow, mut n) = (0usize, 0.0_f32, 0.0_f32);
    for y in (outer.y.max(0.0) as usize)..(outer.bottom().min(fh as f32) as usize) {
        for x in (outer.x.max(0.0) as usize)..(outer.right().min(fw as f32) as usize) {
            if inner.contains(x as f32, y as f32) {
                continue;
            }
            let i = (y * fw as usize + x) * 4;
            let sum = rgba[i] as f32 + rgba[i + 1] as f32 + rgba[i + 2] as f32;
            if sum > 640.0 {
                ring += 1;
            }
            glow += sum;
            n += 1.0;
        }
    }
    (ring, glow / n.max(1.0))
}

#[test]
fn a_hovered_card_has_a_ring_and_a_keyboard_focused_card_has_a_glow_instead() {
    let mut st = stage();
    let mut failures = Vec::new();
    for case in cases().into_iter().filter(|c| !c.pill) {
        let (w, h) = case.size;
        let mut a = (case.build)();
        common::rested(&mut a, &mut st, w, h);
        hover(&mut a, &mut st, w, h, case.other);
        let (rest_ring, rest_glow) = probe(&mut st, &mut a, w, h, case.cell);
        hover(&mut a, &mut st, w, h, case.cell);
        let (hover_ring, hover_glow) = probe(&mut st, &mut a, w, h, case.cell);
        key(&mut a, case.there_and_back.0);
        frames(&mut a, &mut st, w, h, 20);
        key(&mut a, case.there_and_back.1);
        frames(&mut a, &mut st, w, h, 60);
        let (key_ring, key_glow) = probe(&mut st, &mut a, w, h, case.cell);
        let line = format!(
            "{}: ring pixels rest {rest_ring} hover {hover_ring} keyboard {key_ring}, band mean rest {rest_glow:.1} hover {hover_glow:.1} keyboard {key_glow:.1}",
            case.name
        );
        println!("{line}");
        if hover_ring < rest_ring + 150 {
            failures.push(format!("{line}: no hover ring"));
        }
        if key_ring + 150 > hover_ring {
            failures.push(format!("{line}: keyboard focus draws the hover ring"));
        }
        if key_glow <= hover_glow + 1.0 {
            failures.push(format!("{line}: keyboard glow is not stronger than hover"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_rest_helper_is_a_fixed_point() {
    let mut st = stage();
    let (w, h) = (390.0, 844.0);
    let mut a = tab(Destination::Library, true);
    let cell = (0, 0);
    let reduced = a.env.settings.reduced;
    common::rested(&mut a, &mut st, w, h);
    assert_eq!(a.env.settings.reduced, reduced, "rested restores motion");
    let rested = mean_luma(&mut st, &mut a, w, h, cell);
    std::thread::sleep(std::time::Duration::from_millis(400));
    frames(&mut a, &mut st, w, h, 120);
    let later = mean_luma(&mut st, &mut a, w, h, cell);
    assert!(
        (rested - later).abs() < 0.5,
        "the shared rest helper returned before the picture settled: {rested} vs {later}"
    );
}

#[test]
fn a_scene_with_images_still_arriving_or_pixels_still_changing_is_not_rested() {
    struct NeverArrives;
    impl tv_app::images::Fetcher for NeverArrives {
        fn fetch(&self, _: &tv_app::images::ImageSource) -> Result<Vec<u8>, String> {
            std::thread::park();
            Err("held".into())
        }
    }
    assert!(common::is_calm(0, 0));
    assert!(!common::is_calm(0, 1));
    assert!(!common::is_calm(common::CALM_DRIFT_BYTES, 0));
    assert!(!common::is_calm(922_686, 0));
    assert!(
        !common::is_calm(300, 0),
        "a blinking caret changes 300 bytes and is motion"
    );
    ui::set_pointer_mode(false);
    ui::set_high_contrast(false);
    let mut st = Stage::with_fetcher(
        std::sync::Arc::new(glass_bench_render::Gpu::headless().unwrap()),
        std::sync::Arc::new(NeverArrives),
        tv_app::images::DiskCache::new(
            std::env::temp_dir().join(format!("tvb-hover-never-{}", std::process::id())),
            1 << 20,
        ),
    )
    .unwrap();
    let (w, h) = (1280.0, 720.0);
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(Destination::Library.index());
    a.wait_loaded();
    let mut waiting = 0;
    for _ in 0..60 {
        frames(&mut a, &mut st, w, h, 1);
        if st.tex.in_flight() > 0 {
            waiting += 1;
            assert!(!common::is_calm(0, st.tex.in_flight()));
        }
    }
    assert!(
        waiting > 0,
        "the library scene never had an image in flight to judge"
    );
}

#[test]
fn the_shared_setup_clears_pointer_mode_left_by_an_earlier_test() {
    ui::set_pointer_mode(true);
    let _st = stage();
    assert!(!ui::pointer_mode());
}

#[test]
fn a_tap_leaves_no_hover_pill_behind_after_the_finger_lifts() {
    let mut st = stage();
    let (w, h) = (390.0, 844.0);
    let mut a = tab(Destination::Library, true);
    common::rested(&mut a, &mut st, w, h);
    let cell = (0, 0);
    let rest = mean_luma(&mut st, &mut a, w, h, cell);
    let at = a.slot_center(0, 0).unwrap();
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        a.input(Event::Touch { id: 1, phase, at });
    }
    frames(&mut a, &mut st, w, h, 60);
    let after = mean_luma(&mut st, &mut a, w, h, cell);
    assert!(
        (after - rest).abs() < 1.0,
        "a hover pill is stuck after a tap: rest {rest} after {after}"
    );
}
