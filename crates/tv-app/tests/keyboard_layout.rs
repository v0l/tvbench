use std::path::PathBuf;
use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::setup_boot;
use tv_app::stage::Stage;
use tv_core::registry::MemoryCredentials;
use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_specs};
use tv_core::setup::keyboard::{action_cells, action_row, cols, letter_rows};
use tv_core::sources::Book;
use tv_core::sources::editor::{Row, Stage as EditorStage};

pub(crate) const SIZES: [(f32, f32); 8] = [
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
    (5120.0, 1440.0),
    (1080.0, 1920.0),
    (1280.0, 800.0),
];

pub(crate) fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

pub(crate) fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-kbl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub(crate) fn paint(app: &mut App, st: &mut Stage, w: f32, h: f32) {
    for _ in 0..3 {
        app.settle(0.3);
        st.begin_frame(1.0 / 60.0);
        app.paint(st, w, h);
    }
}

fn cells_in(row: usize) -> usize {
    if row == action_row() {
        action_cells().len()
    } else {
        cols()
    }
}

pub(crate) fn gap(r: &Rect, x: f32) -> f32 {
    if x < r.x {
        r.x - x
    } else if x > r.x + r.w {
        x - r.x - r.w
    } else {
        0.0
    }
}

fn reach(app: &mut App, row: usize, col: usize) {
    for _ in 0..letter_rows() + 1 {
        app.press(Key::Up);
    }
    for _ in 0..cols() {
        app.press(Key::Left);
    }
    for _ in 0..col {
        app.press(Key::Right);
    }
    for _ in 0..row {
        app.press(Key::Down);
    }
}

fn check_every_down_move(what: &str, app: &mut App, st: &mut Stage, w: f32, h: f32) {
    paint(app, st, w, h);
    for row in 0..action_row() {
        let below = row + 1;
        let drawn: Vec<Rect> = (0..cells_in(below))
            .map(|c| app.slot_rect(below, c).expect("drawn key"))
            .collect();
        for col in 0..cells_in(row) {
            reach(app, row, col);
            assert_eq!(app.osk_focus(), Some((row, col)), "{what} {w}x{h}");
            let from = app.slot_rect(row, col).unwrap();
            let x = from.x + from.w / 2.0;
            let want = (0..drawn.len())
                .min_by(|a, b| gap(&drawn[*a], x).partial_cmp(&gap(&drawn[*b], x)).unwrap())
                .unwrap();
            app.press(Key::Down);
            assert_eq!(
                app.osk_focus(),
                Some((below, want)),
                "{what} {w}x{h}: down from row {row} col {col}"
            );
            let landed = app.slot_rect(below, want).unwrap();
            assert!(
                gap(&landed, x) <= 0.5 * (landed.w + 12.0),
                "{what} {w}x{h}: row {row} col {col} lands away from its x"
            );
            app.press(Key::Up);
            assert_eq!(
                app.osk_focus(),
                Some((row, col)),
                "{what} {w}x{h}: up after down from row {row} col {col}"
            );
        }
    }
}

pub(crate) fn setup_app(dir: &std::path::Path) -> App {
    let conns = fake_connectors(
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = setup_boot::runner(
        Arc::new(FakeNetwork::wired()),
        conns.clone(),
        dir.to_path_buf(),
    );
    let factory = setup_boot::factory(fake_specs(), conns, dir.to_path_buf());
    let mut app = App::new();
    app.begin_setup(runner, factory);
    tv_wait::until("the setup sources screen", || {
        app.step(1.0 / 60.0);
        matches!(app.setup_screen(), Some(tv_core::setup::Screen::Sources))
    });
    app
}

#[test]
fn a_window_with_its_own_keyboard_gets_no_letter_keys() {
    let mut st = stage();
    let (w, h) = SIZES[0];
    let mut app = App::new();
    open_search(&mut app, &mut st, w, h);
    assert!(app.slot_rect(0, 0).is_some());
    tv_app::osk::provide_system_keyboard();
    paint(&mut app, &mut st, w, h);
    assert_eq!(app.slot_rect(0, 0), None);
}

#[test]
fn the_setup_keyboard_focus_follows_the_keys_it_draws_at_every_size() {
    let mut st = stage();
    for (w, h) in SIZES {
        let dir = temp("setup");
        let mut app = setup_app(&dir);
        for k in [Key::Right, Key::Right, Key::Select, Key::Select] {
            app.press(k);
            app.settle(0.3);
        }
        assert!(app.osk_focus().is_some(), "keyboard not open");
        check_every_down_move("setup keyboard", &mut app, &mut st, w, h);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn the_sources_form_keyboard_focus_follows_the_keys_it_draws_at_every_size() {
    let mut st = stage();
    for (w, h) in SIZES {
        let dir = temp("sources");
        let mut a = App::stress();
        a.book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
        a.wait_loaded();
        a.open_tab(tv_app::nav::Destination::Settings.index());
        a.settle(0.3);
        let add_row = a.settings_provider_rows() - 1;
        for _ in 0..100 {
            let now = a.focused().unwrap().0;
            if now == add_row {
                break;
            }
            a.press(if now < add_row { Key::Down } else { Key::Up });
        }
        a.press(Key::Select);
        let at = a
            .sources_editor()
            .unwrap()
            .types()
            .iter()
            .position(|t| t.kind == "jellyfin")
            .unwrap();
        for _ in 0..at + 1 {
            a.press(Key::Right);
        }
        a.press(Key::Select);
        for _ in 0..60 {
            let ed = a.sources_editor().unwrap();
            let want = ed
                .rows()
                .iter()
                .position(|r| r.row == Row::Field("url"))
                .unwrap();
            if ed.selected() == want {
                break;
            }
            a.press(if want > ed.selected() {
                Key::Down
            } else {
                Key::Up
            });
        }
        a.press(Key::Select);
        assert!(matches!(
            a.sources_stage(),
            Some(EditorStage::Keyboard { .. })
        ));
        check_every_down_move("sources keyboard", &mut a, &mut st, w, h);
        let _ = std::fs::remove_dir_all(dir);
    }
}

pub(crate) fn open_search(app: &mut App, st: &mut Stage, w: f32, h: f32) {
    app.wait_loaded();
    app.open_tab(tv_app::nav::Destination::Search.index());
    paint(app, st, w, h);
    assert_eq!(app.screen_name(), "search");
}

#[test]
fn the_search_keyboard_keeps_its_column_between_rows_at_every_size() {
    let mut st = stage();
    for (w, h) in SIZES {
        let mut app = App::new();
        open_search(&mut app, &mut st, w, h);
        for row in 0..3usize {
            for col in 0..7usize {
                for _ in 0..3 {
                    if app.focused().is_some_and(|f| f.0 > 0) {
                        app.press(Key::Up);
                    }
                }
                for _ in 0..7 {
                    app.press(Key::Left);
                }
                for _ in 0..col {
                    app.press(Key::Right);
                }
                for _ in 0..row {
                    app.press(Key::Down);
                }
                assert_eq!(app.focused(), Some((row, col)), "{w}x{h}");
                let from = app.slot_rect(row, col).unwrap();
                let x = from.x + from.w / 2.0;
                let drawn: Vec<Rect> = (0..7).map(|c| app.slot_rect(row + 1, c).unwrap()).collect();
                let want = (0..7)
                    .min_by(|a, b| gap(&drawn[*a], x).partial_cmp(&gap(&drawn[*b], x)).unwrap())
                    .unwrap();
                app.press(Key::Down);
                assert_eq!(
                    app.focused(),
                    Some((row + 1, want)),
                    "{w}x{h} down from {row},{col}"
                );
                app.press(Key::Up);
                assert_eq!(
                    app.focused(),
                    Some((row, col)),
                    "{w}x{h} back up from {row},{col}"
                );
            }
        }
    }
}
