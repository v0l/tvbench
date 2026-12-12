use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_core::input::{Event, KeyName, Mods};

type TextBox = (String, f32, f32, f32, f32);

const SHAPES: [(f32, f32); 5] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
    (390.0, 844.0),
    (1080.0, 1920.0),
];

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn frame(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<TextBox> {
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, w, h);
    app.step(1.0 / 60.0);
    p.text_boxes()
}

fn settled(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<TextBox> {
    for _ in 0..3 {
        app.settle(0.5);
        frame(app, st, w, h);
    }
    frame(app, st, w, h)
}

fn channels_app(names: &[String], tag: &str) -> App {
    use tv_core::registry::{ProviderEntry, Registry};
    use tv_providers::iptv::Iptv;
    let mut list = String::from("#EXTM3U\n");
    for (i, n) in names.iter().enumerate() {
        list.push_str(&format!(
            "#EXTINF:-1 tvg-id=\"{i}\" tvg-chno=\"{i}\" group-title=\"tv\",{n}\nhttp://box:8875/?freq=10847&pids={i}\n"
        ));
    }
    let path = std::env::temp_dir().join(format!("tvb-grid-{tag}-{}.m3u", std::process::id()));
    std::fs::write(&path, list).unwrap();
    let mut r = Registry::new();
    let entry = ProviderEntry {
        id: "sat".into(),
        kind: "iptv".into(),
        enabled: true,
        name: Some("Satellite".into()),
        url: None,
        path: None,
        credentials: None,
        options: Default::default(),
    };
    r.add_instance(
        entry,
        Arc::new(Iptv::new("sat", "Satellite", path.to_str().unwrap(), None)),
    );
    let mut app = App::with_data(tv_app::data::Data::new(r));
    app.wait_loaded();
    app
}

fn numbered(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("BBC One Wales {i} HD")).collect()
}

fn searched(n: usize, query: &str, names: &[String]) -> App {
    let mut app = channels_app(names, &format!("{n}"));
    app.open_tab(Destination::Search.index());
    app.type_text(query);
    app.wait_loaded();
    assert_eq!(app.search_results().len(), n, "result count for {query}");
    app.settle(0.5);
    app
}

fn into_results(app: &mut App) {
    for _ in 0..4 {
        app.press(Key::Down);
        app.settle(0.2);
    }
    assert_eq!(app.focused().unwrap().0, 4, "Down from the keys lands on the first result row");
}

fn focused_index(app: &App) -> usize {
    let (row, col) = app.focused().unwrap();
    let per = (0..64)
        .find(|c| app.slot_center(4, *c).is_none())
        .unwrap();
    (row - 4) * per + col
}

fn app_cols(app: &App) -> usize {
    (0..64).find(|c| app.slot_center(4, *c).is_none()).unwrap()
}

fn inside(b: &TextBox, w: f32, h: f32) -> bool {
    b.1 >= -1.0 && b.2 >= -1.0 && b.1 + b.3 <= w + 1.0 && b.2 + b.4 <= h + 1.0
}

fn assert_focus_visible(app: &mut App, st: &mut Stage, w: f32, h: f32, what: &str) {
    let (row, col) = app.focused().unwrap();
    let boxes = settled(app, st, w, h);
    let at = app
        .slot_center(row, col)
        .unwrap_or_else(|| panic!("{what} at {w}x{h}: focused cell {row},{col} has no slot"));
    assert!(
        at.x > 1.0 && at.y > 1.0 && at.x < w - 1.0 && at.y < h - 1.0,
        "{what} at {w}x{h}: focused card centre ({}, {}) is off screen",
        at.x,
        at.y
    );
    for b in boxes.iter().filter(|b| b.0.starts_with("BBC One Wales") || b.0.starts_with("RT")) {
        if b.2 + b.4 > 0.0 && b.2 < h {
            assert!(
                inside(b, w, h) || b.2 < 0.0,
                "{what} at {w}x{h}: {:?} cut by the window at ({}, {}) {}x{}",
                b.0,
                b.1,
                b.2,
                b.3,
                b.4
            );
        }
    }
    let focused_title = boxes
        .iter()
        .any(|b| b.0.starts_with("BBC One Wales") && inside(b, w, h) && b.1 <= at.x && at.x <= b.1 + b.3 + 200.0);
    assert!(focused_title, "{what} at {w}x{h}: no title shown under the focused card");
}

#[test]
fn focus_walked_right_through_results_stays_on_screen() {
    let mut st = stage();
    for n in [10, 40] {
        for (w, h) in SHAPES {
            let mut app = searched(n, "bbc", &numbered(n));
            frame(&mut app, &mut st, w, h);
            into_results(&mut app);
            let mut seen = vec![focused_index(&app)];
            for step in 0..n + 2 {
                app.press(Key::Right);
                app.settle(0.2);
                if step % 3 == 0 || step + 1 >= n {
                    assert_focus_visible(&mut app, &mut st, w, h, &format!("{n} results right {step}"));
                }
                let i = focused_index(&app);
                if !seen.contains(&i) {
                    seen.push(i);
                }
            }
            assert_eq!(seen.len(), n.min(app_cols(&app)), "{n} at {w}x{h}: walking right covers the whole row");
        }
    }
}

#[test]
fn every_result_is_reachable_by_down_and_right() {
    let mut st = stage();
    for n in [1, 10, 40] {
        for (w, h) in SHAPES {
            let mut app = searched(n, "bbc", &numbered(n));
            frame(&mut app, &mut st, w, h);
            into_results(&mut app);
            let mut last = focused_index(&app);
            for _ in 0..n * 2 {
                app.press(Key::Down);
                app.press(Key::Right);
                let i = focused_index(&app);
                assert!(i >= last, "{n} at {w}x{h}: focus went backwards");
                last = i;
            }
            for _ in 0..40 {
                app.press(Key::Right);
            }
            assert_eq!(focused_index(&app), n - 1, "{n} results at {w}x{h}: last result not reached");
            assert_focus_visible(&mut app, &mut st, w, h, &format!("{n} results last"));
        }
    }
}

#[test]
fn up_from_the_first_result_row_returns_to_the_keys() {
    let mut st = stage();
    for (w, h) in SHAPES {
        let mut app = searched(10, "bbc", &numbered(10));
        frame(&mut app, &mut st, w, h);
        into_results(&mut app);
        app.press(Key::Up);
        assert_eq!(app.focused().unwrap().0, 3, "{w}x{h}");
    }
}

#[test]
fn result_rows_settle_on_the_anchor_line_once_the_list_can_scroll() {
    let mut st = stage();
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (2560.0, 1440.0)] {
        let mut app = searched(40, "bbc", &numbered(40));
        frame(&mut app, &mut st, w, h);
        into_results(&mut app);
        let lay = tv_app::layout::Layout::new(w, h, 0);
        let mut line = Vec::new();
        for _ in 0..6 {
            let _ = settled(&mut app, &mut st, w, h);
            let (row, col) = app.focused().unwrap();
            let r = app.slot_rect(row, col).unwrap();
            line.push((row, r.center().1 / lay.h));
            app.press(Key::Down);
        }
        println!("RESULTS {w}x{h} {line:?}");
        for (row, f) in line.iter().skip(2) {
            assert!(
                (f - tv_core::scroll::ANCHOR).abs() < 0.01,
                "{w}x{h} results row {row}: card centre at {f:.3} of the screen"
            );
        }
    }
}

#[test]
fn page_down_jumps_a_page_of_rows() {
    let mut st = stage();
    for (w, h) in SHAPES {
        let mut app = searched(40, "bbc", &numbered(40));
        frame(&mut app, &mut st, w, h);
        into_results(&mut app);
        let row = app.focused().unwrap().0;
        app.input(Event::Key {
            key: KeyName::PageDown,
            down: true,
            mods: Mods::default(),
            repeat: false,
        });
        app.settle(0.3);
        assert_eq!(
            app.focused().unwrap().0,
            row + tv_core::focus::PAGE_ROWS,
            "{w}x{h}: Page Down moves a page"
        );
        assert_focus_visible(&mut app, &mut st, w, h, "after page down");
    }
}

#[test]
fn results_never_overlap_and_captions_stay_unclipped() {
    let mut st = stage();
    for n in [1, 10, 40] {
        for (w, h) in SHAPES {
            let mut app = searched(n, "bbc", &numbered(n));
            frame(&mut app, &mut st, w, h);
            into_results(&mut app);
            for step in 0..6 {
                let boxes = settled(&mut app, &mut st, w, h);
                let scale = (h / 1080.0).min(w / 1500.0);
                let shown: Vec<&TextBox> = boxes
                    .iter()
                    .filter(|b| b.2 >= 150.0 * scale && b.2 + b.4 <= h && b.1 >= 0.0 && b.1 + b.3 <= w)
                    .collect();
                for (i, a) in shown.iter().enumerate() {
                    for b in &shown[i + 1..] {
                        let x = a.1 < b.1 + b.3 - 1.0 && b.1 < a.1 + a.3 - 1.0;
                        let y = a.2 < b.2 + b.4 - 1.0 && b.2 < a.2 + a.4 - 1.0;
                        assert!(
                            !(x && y),
                            "{n} at {w}x{h} step {step}: {:?} overlaps {:?}",
                            a.0,
                            b.0
                        );
                    }
                }
                for b in boxes.iter().filter(|b| b.0.starts_with("BBC One") && b.2 > 0.0 && b.2 < h) {
                    assert!(b.1 >= -1.0 && b.1 + b.3 <= w + 1.0, "{n} at {w}x{h}: {:?} clipped by the side", b.0);
                }
                app.press(Key::Down);
                app.press(Key::Right);
            }
        }
    }
}

#[test]
fn the_count_line_stays_above_and_nothing_shifts_while_typing() {
    let mut st = stage();
    let (w, h) = (1920.0, 1080.0);
    let mut app = channels_app(&numbered(40), "typing");
    app.open_tab(Destination::Search.index());
    app.type_text("bbc");
    app.wait_loaded();
    settled(&mut app, &mut st, w, h);
    let keys_before: Vec<_> = (0..4)
        .map(|r| app.slot_center(r, 0).unwrap())
        .collect();
    let boxes = settled(&mut app, &mut st, w, h);
    assert!(boxes.iter().any(|b| b.0 == "40 results"));
    app.type_text("b");
    app.wait_loaded();
    settled(&mut app, &mut st, w, h);
    let keys_after: Vec<_> = (0..4)
        .map(|r| app.slot_center(r, 0).unwrap())
        .collect();
    assert_eq!(keys_before, keys_after, "keys move when results change");
    assert!(app.focused().unwrap().0 < 4, "focus stays on the keyboard while typing");
}

#[test]
fn rte_journey_through_the_keyboard_details_and_back() {
    let mut st = stage();
    let names: Vec<String> = [
        "RT\u{c9}2 HD", "2FM", "RT\u{c9} News", "RT\u{c9} R na G", "RT\u{c9} One HD", "RT\u{c9} 2+1",
        "RT\u{c9} KIDSjr", "RT\u{c9} Gold", "RT\u{c9} Lyric", "RT\u{c9} Pulse",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut app = channels_app(&names, "rte");
        app.open_tab(Destination::Search.index());
        frame(&mut app, &mut st, w, h);
        let keys = ["opqrstu", "hijklmn", "abcdefg"];
        let spots = [('r', 2usize, 3usize), ('t', 2, 5), ('e', 0, 4)];
        for (c, row, col) in spots {
            assert_eq!(keys[if row == 2 { 0 } else { 2 }].chars().nth(col), Some(c));
            loop {
                let (fr, fc) = app.focused().unwrap();
                let key = if fr < row {
                    Key::Down
                } else if fr > row {
                    Key::Up
                } else if fc < col {
                    Key::Right
                } else if fc > col {
                    Key::Left
                } else {
                    break;
                };
                app.press(key);
            }
            app.press(Key::Select);
            app.wait_loaded();
        }
        assert_eq!(app.field_text().as_deref(), Some("rte"));
        app.settle(0.5);
        let found = app.search_results();
        assert!(found.len() >= 8, "{} results for rte", found.len());
        into_results(&mut app);
        let target = found.len().min(10) - 1;
        for _ in 0..target {
            app.press(Key::Right);
            app.settle(0.15);
        }
        let want = focused_index(&app);
        assert_focus_visible_rte(&mut app, &mut st, w, h);
        app.press(Key::Select);
        app.settle(1.0);
        assert_eq!(app.details_open(), 1, "{w}x{h}: Select opens details");
        app.press(Key::Back);
        app.settle(1.0);
        assert_eq!(app.details_open(), 0);
        assert_eq!(app.screen_name(), "search");
        assert_eq!(focused_index(&app), want, "{w}x{h}: Back returns to the same result");
        assert_focus_visible_rte(&mut app, &mut st, w, h);
    }
}

fn assert_focus_visible_rte(app: &mut App, st: &mut Stage, w: f32, h: f32) {
    let (row, col) = app.focused().unwrap();
    let boxes = settled(app, st, w, h);
    let at = app.slot_center(row, col).unwrap();
    assert!(at.x > 1.0 && at.y > 1.0 && at.x < w - 1.0 && at.y < h - 1.0, "{w}x{h}: focused card off screen");
    for b in boxes.iter().filter(|b| b.0.starts_with("RT")) {
        if b.2 > 0.0 && b.2 < h {
            assert!(inside(b, w, h), "{w}x{h}: {:?} cut at ({}, {})", b.0, b.1, b.2);
        }
    }
}

#[test]
fn stills_of_the_wrapped_grid() {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    let mut st = stage();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut app = searched(40, "bbc", &numbered(40));
        into_results(&mut app);
        for _ in 0..9 {
            app.press(Key::Right);
        }
        app.settle(0.8);
        for _ in 0..3 {
            frame(&mut app, &mut st, w, h);
        }
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("search_grid_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}
