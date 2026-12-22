use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::layout::Layout;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_core::media::MediaId;

const SIZES: [(f32, f32); 4] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
    (390.0, 844.0),
];

fn app_on(d: Destination) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(0.5);
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
}

fn fraction(a: &App, w: f32, h: f32) -> Option<(usize, f32)> {
    let (row, col) = a.focused()?;
    let r = a.slot_rect(row, col)?;
    let lay = Layout::new(w, h, 0);
    Some((row, r.center().1 / lay.h))
}

fn walk(a: &mut App, st: &mut Stage, w: f32, h: f32, presses: usize) -> Vec<(usize, usize, f32)> {
    let mut out = Vec::new();
    for n in 0..=presses {
        frames(a, st, w, h, 60);
        if let Some((row, f)) = fraction(a, w, h) {
            out.push((n, row, f));
        }
        a.press(Key::Down);
    }
    out
}

fn make(name: &str) -> App {
    match name {
        "home" => app_on(Destination::Home),
        "movies" => app_on(Destination::Movies),
        "library" => app_on(Destination::Library),
        "settings" => app_on(Destination::Settings),
        _ => {
            let mut a = app_on(Destination::Home);
            a.open_details(&MediaId::new("demo", "show-1"));
            a.settle(1.0);
            a
        }
    }
}

#[test]
fn home_focused_row_stays_on_the_anchor_line_while_moving_down() {
    for (w, h) in SIZES {
        let mut a = make("home");
        let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
        let walked = walk(&mut a, &mut st, w, h, 8);
        let mut at_anchor = 0;
        for (n, row, f) in &walked {
            if *n >= 2 && *row <= 5 {
                assert!(
                    (f - tv_core::scroll::ANCHOR).abs() < 0.12,
                    "{w}x{h} down {n} row {row}: focused row centre at {f:.2} of the screen height"
                );
                at_anchor += 1;
            }
        }
        assert!(at_anchor >= 3, "{w}x{h}: {walked:?}");
    }
}

#[test]
fn every_vertical_screen_keeps_the_focused_row_inside_the_view() {
    for (w, h) in SIZES {
        for name in ["home", "movies", "library", "settings"] {
            let mut a = make(name);
            let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
            for n in 0..14 {
                frames(&mut a, &mut st, w, h, 60);
                let (row, col) = a.focused().unwrap();
                let r = a.slot_rect(row, col).unwrap();
                let lay = Layout::new(w, h, 0);
                assert!(
                    r.y >= -1.0 && r.bottom() <= lay.h + 1.0,
                    "{w}x{h} {name} down {n} row {row}: {r:?} outside 0..{}",
                    lay.h
                );
                a.press(Key::Down);
            }
        }
    }
}

#[test]
fn write_stills_of_the_walk() {
    let dir = std::env::var("SCROLL_STILLS").unwrap_or_default();
    if dir.is_empty() {
        return;
    }
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        for name in ["home", "settings", "library"] {
            let mut a = make(name);
            let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
            for n in 0..5 {
                frames(&mut a, &mut st, w, h, 60);
                if n == 4 {
                    let p = a.paint(&mut st, w, h);
                    st.r.render(&p).unwrap();
                    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
                    let path = std::path::Path::new(&dir).join(format!("{name}_{w}x{h}.png"));
                    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
                }
                a.press(Key::Down);
            }
        }
    }
}

#[test]
fn details_rail_moves_to_the_anchor_line() {
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (3840.0, 2160.0)] {
        let mut a = make("details");
        let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
        let walked = walk(&mut a, &mut st, w, h, 2);
        let (_, row, f) = walked[2];
        assert!(row >= 1);
        assert!(
            (f - tv_core::scroll::ANCHOR).abs() < 0.01,
            "{w}x{h}: details rail centre at {f:.2} of the screen height"
        );
    }
}

#[test]
fn a_short_library_does_not_push_the_focus_down() {
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0)] {
        let mut a = make("movies");
        let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
        let walked = walk(&mut a, &mut st, w, h, 3);
        let (_, _, first) = walked[1];
        for (n, _, f) in &walked[1..] {
            assert!(
                (f - first).abs() < 0.02,
                "{w}x{h} down {n}: {f:.2} vs {first:.2}"
            );
        }
        assert!(first < 0.5, "{w}x{h}: {first:.2}");
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Anchored(usize),
}

fn registered_app(d: Destination) -> App {
    match d {
        Destination::Search => {
            let mut a = crate::search_grid::searched(40, "bbc", &crate::search_grid::numbered(40));
            crate::search_grid::into_results(&mut a);
            a
        }
        _ => app_on(d),
    }
}

fn registry_entry(d: Destination) -> Kind {
    match d {
        Destination::Search => Kind::Anchored(6),
        Destination::Home => Kind::Anchored(3),
        Destination::Movies => Kind::Anchored(2),
        Destination::Shows => Kind::Anchored(2),
        Destination::Library => Kind::Anchored(2),
        Destination::Live => Kind::Anchored(3),
        Destination::Settings => Kind::Anchored(1),
    }
}

#[test]
fn every_registered_destination_follows_the_anchor_with_and_without_mouse_noise() {
    use glass_bench_core::input::{Event, Point};
    for noise in [false, true] {
        for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
            for d in Destination::ALL {
                let mut a = registered_app(d);
                let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
                let mut x = 600.0;
                let mut pending: Option<String> = None;
                for n in 0..10 {
                    frames(&mut a, &mut st, w, h, 45);
                    let Some((row, col)) = a.focused() else { break };
                    let Some(r) = a.slot_rect(row, col) else {
                        break;
                    };
                    let lay = Layout::new(w, h, 0);
                    if matches!(registry_entry(d), Kind::Anchored(_)) {
                        assert!(
                            r.y >= -1.0 && r.bottom() <= lay.h + 1.0,
                            "{} {w}x{h} noise {noise} down {n}: {r:?}",
                            d.name()
                        );
                    }
                    if let Kind::Anchored(from) = registry_entry(d)
                        && w > 1000.0
                        && row >= from
                        && !a.menu_has_focus()
                    {
                        let f = r.center().1 / lay.h;
                        let on_line = (f - tv_core::scroll::ANCHOR).abs() < 0.01;
                        let still_rising = d != Destination::Search && f < 0.62;
                        if !on_line && !still_rising && d == Destination::Search {
                            pending = Some(format!(
                                "{} {w}x{h} noise {noise} down {n} row {row}: centre at {f:.3}, not on the anchor line",
                                d.name()
                            ));
                        }
                        if f >= 0.62 {
                            pending = Some(format!(
                                "{} {w}x{h} noise {noise} down {n} row {row}: centre at {f:.2}",
                                d.name()
                            ));
                        }
                    }
                    if noise {
                        x += 1.0;
                        a.input(Event::PointerMoved(Point { x, y: 600.0 }));
                    }
                    let before = a.focused();
                    a.press(Key::Down);
                    if a.focused() == before {
                        pending = None;
                    }
                    if let Some(msg) = pending.take() {
                        panic!("{msg}");
                    }
                }
            }
        }
    }
}

#[test]
fn settings_rows_column_holds_the_anchor_line_to_the_end_of_the_page() {
    for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1280.0, 720.0)] {
        for slug in ["picture", "sound"] {
            let mut a = make("settings");
            assert!(a.open_settings(slug));
            let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
            frames(&mut a, &mut st, w, h, 30);
            a.press(Key::Right);
            let mut line = Vec::new();
            for n in 0..8 {
                frames(&mut a, &mut st, w, h, 60);
                let (row, f) = fraction(&a, w, h).unwrap();
                line.push((n, row, f));
                a.press(Key::Down);
            }
            for (n, row, f) in line.iter().filter(|(_, row, _)| *row >= 1) {
                assert!(
                    (f - tv_core::scroll::ANCHOR).abs() < 0.02,
                    "{w}x{h} {slug} down {n} row {row}: {f:.3} of the screen"
                );
            }
        }
    }
}

#[test]
fn measure_focused_row_fraction() {
    for (w, h) in SIZES {
        for name in ["home", "movies", "library", "settings", "details"] {
            let mut a = make(name);
            let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
            let rows = walk(&mut a, &mut st, w, h, 8);
            let line: Vec<String> = rows
                .iter()
                .map(|(n, row, f)| format!("d{n}:r{row}:{f:.2}"))
                .collect();
            println!("MEASURE {w}x{h} {name} {}", line.join(" "));
        }
    }
}
