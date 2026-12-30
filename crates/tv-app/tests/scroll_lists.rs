use std::sync::Arc;

use glasswork_core::focus::Key;
use glasswork_core::geom::Rect;
use glasswork_core::input::{Event, Point};
use glasswork_render::Gpu;
use tv_app::app::App;
use tv_app::layout::Layout;
use tv_app::scenes::{enter, scenes};
use tv_app::setup_boot;
use tv_app::stage::Stage;
use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs};

use crate::scroll_walk::frames;

const ROWS: usize = 24;
const SECOND_LIST: usize = 1_000_000;

const FITS: &[(&str, u32, &str)] = &[(
    "network",
    390,
    "every network row fits a phone view, so the list never scrolls",
)];

#[derive(Clone, Copy, PartialEq)]
enum Line {
    Screen,
    Window,
    FirstCard,
}

#[derive(Clone, Copy)]
enum Cursor {
    Setup,
    Panel(usize),
}

struct List {
    name: &'static str,
    build: fn() -> App,
    line: Line,
    cursor: Cursor,
    sources: &'static [&'static str],
}

fn tuner() -> App {
    use tv_core::media::{FrontendRow, SignalReading};
    let rows = (0..ROWS)
        .map(|i| FrontendRow {
            index: i as _,
            name: format!("Frontend {i}"),
            kind: "DVB-S2".into(),
            in_use: false,
            freq_mhz: 10847,
            reading: SignalReading {
                locked: true,
                strength: 80,
                quality: 66,
            },
        })
        .collect();
    let mut a = App::new();
    a.wait_loaded();
    a.open_tuner_with(vec![("Dish".into(), rows)]);
    a.settle(0.5);
    a
}

fn scan() -> App {
    use tv_providers::tuner::book::Kind;
    use tv_providers::tuner::connector::ScanView;
    use tv_providers::tuner::progress::{Board, FoundService, Phase};
    let lines = (0..ROWS)
        .map(|i| (10_700_000 + i as u32 * 1000, format!("{i} services")))
        .collect();
    let mut board = Board::new(0, 2500);
    board.services(
        (0..ROWS as u16)
            .map(|i| FoundService {
                key: format!("{i}"),
                name: format!("Service {i}"),
                number: 0,
                kind: Kind::Tv,
                encrypted: false,
                hd: false,
                freq_khz: 10_700_000,
                service_id: i,
                pids: Vec::new(),
            })
            .collect(),
    );
    let mut a = App::new();
    a.wait_loaded();
    a.open_scan_showing(ScanView {
        generation: 1,
        running: false,
        phase: Phase::Finished,
        done: ROWS as u32,
        total: ROWS as u32,
        found: ROWS as u32,
        label: String::new(),
        lines: Arc::new(lines),
        error: None,
        error_detail: None,
        board,
        rev: 1,
        now_ms: 14_000,
    });
    a.press(Key::Down);
    a.settle(0.5);
    a
}

fn scan_services() -> App {
    let mut a = scan();
    a.press(Key::Right);
    a.press(Key::Down);
    a.settle(0.5);
    a
}

fn sources_form() -> App {
    tv_providers::lan::isolate(true);
    let mut a = App::stress();
    a.wait_loaded();
    let scene = scenes()
        .into_iter()
        .find(|s| s.name == "sources_form_jellyfin")
        .unwrap();
    enter(&mut a, &scene).unwrap();
    a.settle(0.5);
    a
}

fn setup_with(network: FakeNetwork, servers: usize, tag: &str) -> App {
    let dir = std::env::temp_dir().join(format!("tvb-anchor-{tag}-{}", std::process::id()));
    let found = (0..servers)
        .map(|i| fake_found(&format!("Server {i}"), &format!("http://10.0.0.{i}:8096")))
        .collect();
    let conns = fake_connectors(
        Arc::new(FakeBackend::new().with_found(found)),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = setup_boot::runner(Arc::new(network), conns.clone(), dir.clone());
    let factory = setup_boot::factory(fake_specs(), conns, dir);
    let mut a = App::new();
    a.begin_setup(runner, factory);
    a
}

fn until(a: &mut App, ready: impl Fn(&App) -> bool) {
    let mut st = stage();
    tv_wait::until("the setup screen to fill", || {
        frames(a, &mut st, 1280.0, 720.0, 1);
        ready(a)
    });
}

fn sources_pick() -> App {
    let mut a = setup_with(FakeNetwork::wired(), ROWS * 2, "pick");
    until(&mut a, |a| {
        a.setup_editor()
            .is_some_and(|e| e.detected().len() >= ROWS * 2)
    });
    for _ in 0..ROWS {
        a.press(Key::Up);
        a.step(1.0 / 60.0);
    }
    assert_eq!(a.setup_selected(), Some(0));
    a.settle(0.5);
    a
}

#[cfg(feature = "os")]
fn network() -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.open_network();
    a.settle(0.5);
    a
}

#[cfg(feature = "os")]
fn setup_wifi() -> App {
    let mut net = FakeNetwork::wireless("secret");
    let first = net.networks[0].clone();
    for i in 0..ROWS {
        let mut n = first.clone();
        n.ssid = format!("Network {i}");
        net.networks.push(n);
    }
    let mut a = setup_with(net, 0, "wifi");
    until(&mut a, |a| a.focus_cells().len() > 1);
    a
}

fn lists() -> Vec<List> {
    let list = |name, build, line, cursor, sources| List {
        name,
        build,
        line,
        cursor,
        sources,
    };
    #[cfg_attr(not(feature = "os"), allow(unused_mut))]
    let mut all = vec![
        list(
            "tuner",
            tuner as fn() -> App,
            Line::Screen,
            Cursor::Panel(0),
            &["panel_list.rs"] as &[_],
        ),
        list(
            "scan",
            scan,
            Line::Window,
            Cursor::Panel(0),
            &["view_scan/mod.rs", "view_scan/paint.rs"],
        ),
        list(
            "scan_services",
            scan_services,
            Line::Window,
            Cursor::Panel(1),
            &[],
        ),
        list(
            "sources_form",
            sources_form,
            Line::Window,
            Cursor::Setup,
            &["view_sources/rows.rs", "flow_list.rs"],
        ),
        list(
            "sources_pick",
            sources_pick,
            Line::FirstCard,
            Cursor::Setup,
            &["view_sources/paint.rs"],
        ),
    ];
    #[cfg(feature = "os")]
    all.extend([
        list(
            "network",
            network,
            Line::Window,
            Cursor::Setup,
            &["view_network/paint.rs"],
        ),
        list(
            "setup_wifi",
            setup_wifi,
            Line::Window,
            Cursor::Setup,
            &["view_setup/mod.rs", "view_setup/paint.rs"],
        ),
    ]);
    all
}

const COVERED_ELSEWHERE: &[(&str, &str)] = &[
    ("phone_page.rs", "walked by phone_home and phone_details"),
    ("view_home/mod.rs", "walked by scroll_walk"),
    ("view_library.rs", "walked by scroll_walk"),
    ("view_search.rs", "walked by scroll_walk"),
    ("view_details/mod.rs", "walked by scroll_walk"),
    ("view_live/mod.rs", "walked by scroll_walk"),
    ("list_scroll.rs", "the shared scroller itself"),
    ("about_panes.rs", "scrolls lines of text, no focused row"),
    (
        "info_panel.rs",
        "player overlay columns, not a full screen list",
    ),
    (
        "overlay_view.rs",
        "player overlay menu drawn over video, outside the screen rule",
    ),
];

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn rest(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    frames(a, st, w, h, 45);
}

fn selected(a: &App, cursor: Cursor) -> Option<(usize, usize)> {
    match cursor {
        Cursor::Setup => a.setup_selected().map(|r| (r, 0)),
        Cursor::Panel(column) => Some((a.panel_selected(), column)),
    }
}

fn down_order(row: usize) -> usize {
    if row >= SECOND_LIST {
        SECOND_LIST + ROWS - 1 - (row - SECOND_LIST)
    } else {
        row
    }
}

struct Sample {
    row: usize,
    col: usize,
    rect: Rect,
    centre: f32,
    line: f32,
    half: f32,
    last_shown: usize,
}

fn sample(a: &App, list: &List, w: f32, h: f32, start: Option<f32>) -> Option<Sample> {
    let (row, col) = selected(a, list.cursor)?;
    let rect = a.slot_rect(row, col)?;
    let lay = Layout::new(w, h, 0);
    let same_list: Vec<(usize, Rect)> = a
        .focus_cells()
        .into_iter()
        .filter(|&(r, _)| (r >= SECOND_LIST) == (row >= SECOND_LIST))
        .filter_map(|(r, c)| a.slot_rect(r, c).map(|q| (r, q)))
        .collect();
    let column: Vec<Rect> = same_list
        .iter()
        .map(|c| c.1)
        .filter(|q| (q.x - rect.x).abs() < 1.0)
        .collect();
    let top = column.iter().map(|q| q.y).fold(rect.y, f32::min);
    let pitch = column
        .iter()
        .map(|q| (q.y - rect.y).abs())
        .filter(|d| *d > 1.0)
        .fold(f32::MAX, f32::min);
    let pitch = if pitch == f32::MAX { rect.h } else { pitch };
    let window = pitch * column.len() as f32;
    let anchor = tv_core::scroll::ANCHOR * lay.h;
    let line = if a.on_phone() {
        Line::Screen
    } else {
        list.line
    };
    let line = match line {
        Line::Screen => anchor.clamp(top, top + window),
        Line::Window => top + tv_core::scroll::ANCHOR * window,
        Line::FirstCard => anchor.max(start.unwrap_or(rect.center().1)),
    };
    let last_shown = same_list
        .iter()
        .filter(|c| c.1.bottom() <= lay.h + 1.0)
        .map(|c| down_order(c.0))
        .max()
        .unwrap_or(down_order(row));
    Some(Sample {
        row,
        col,
        rect,
        centre: rect.center().1 / lay.h,
        line: line / lay.h,
        half: (pitch * 0.5 + 1.0) / lay.h,
        last_shown,
    })
}

fn walk_list(list: &List, w: f32, h: f32, noise: bool, failures: &mut Vec<String>) {
    let mut a = (list.build)();
    let mut st = stage();
    let lay = Layout::new(w, h, 0);
    let what = format!("{} {w}x{h} noise {noise}", list.name);
    let mut reached = false;
    let mut moved = false;
    let mut ended = false;
    let mut same = 0;
    let mut last = 0;
    let mut first_shown = 0;
    let mut jitter = 0.0;
    let mut under = Vec::new();
    let mut start: Option<(usize, usize, Rect)> = None;
    rest(&mut a, &mut st, w, h);
    for n in 0..ROWS * 3 {
        rest(&mut a, &mut st, w, h);
        let Some(m) = sample(&a, list, w, h, start.map(|s| s.2.center().1)) else {
            failures.push(format!("{what} down {n}: no focused row on screen"));
            return;
        };
        let &mut (row0, col0, first) = start.get_or_insert((m.row, m.col, m.rect));
        match a.slot_rect(row0, col0) {
            Some(q) => moved |= (q.y - first.y).abs() > 1.0,
            None => moved = true,
        }
        if n == 0 {
            first_shown = m.last_shown;
        }
        last = last.max(m.last_shown);
        let tag = format!(
            "{what} down {n} row {}: centre {:.3} line {:.3} half row {:.3}",
            m.row, m.centre, m.line, m.half
        );
        if m.rect.y < -1.0 || m.rect.bottom() > lay.h + 1.0 {
            failures.push(format!("{tag}: outside the view"));
        }
        let above = m.centre < m.line - m.half;
        let below = m.centre > m.line + m.half;
        if reached && above {
            failures.push(format!("{tag}: fell back above the line"));
        }
        if below {
            under.push((m.last_shown, tag));
        }
        reached |= !above && !below;
        if noise {
            jitter = 1.0 - jitter;
            a.input(Event::PointerMoved(Point {
                x: w * 0.99 + jitter,
                y: h * 0.99,
            }));
        }
        a.press(Key::Down);
        rest(&mut a, &mut st, w, h);
        same = if selected(&a, list.cursor) == Some((m.row, m.col)) {
            same + 1
        } else {
            0
        };
        if same >= 2 {
            ended = true;
            break;
        }
    }
    if !ended {
        failures.push(format!("{what}: did not reach the end of the list"));
    }
    let fits = !moved && first_shown == last;
    let named = FITS.iter().any(|e| e.0 == list.name && e.1 == w as u32);
    if fits != named {
        failures.push(format!(
            "{what}: list fits without scrolling is {fits}, named exception is {named}"
        ));
    }
    if fits {
        return;
    }
    if !reached {
        failures.push(format!("{what}: never reached the anchor line"));
    }
    failures.extend(
        under
            .into_iter()
            .filter(|(shown, _)| *shown < last)
            .map(|(_, tag)| format!("{tag}: under the line with rows still below")),
    );
    let Some((row0, col0, first)) = start else {
        return;
    };
    for _ in 0..ROWS * 3 {
        if selected(&a, list.cursor).is_some_and(|c| c.0 == row0) {
            break;
        }
        a.press(Key::Up);
        rest(&mut a, &mut st, w, h);
    }
    let back = a.slot_rect(row0, col0);
    if !back.is_some_and(|q| (q.y - first.y).abs() < 1.0) {
        failures.push(format!("{what}: back at the top {first:?} is now {back:?}"));
    }
}

fn conforms_at(w: f32, h: f32, noise: bool) {
    let mut failures = Vec::new();
    for list in lists() {
        walk_list(&list, w, h, noise, &mut failures);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_list_screen_holds_the_anchor_line_at_720p() {
    conforms_at(1280.0, 720.0, false);
}

#[test]
fn every_list_screen_holds_the_anchor_line_at_720p_with_input_noise() {
    conforms_at(1280.0, 720.0, true);
}

#[test]
fn every_list_screen_holds_the_anchor_line_at_1080p() {
    conforms_at(1920.0, 1080.0, false);
}

#[test]
fn every_list_screen_holds_the_anchor_line_at_1080p_with_input_noise() {
    conforms_at(1920.0, 1080.0, true);
}

#[test]
fn every_list_screen_holds_the_anchor_line_at_4k() {
    conforms_at(3840.0, 2160.0, false);
}

#[test]
fn every_list_screen_holds_the_anchor_line_at_4k_with_input_noise() {
    conforms_at(3840.0, 2160.0, true);
}

#[test]
fn every_list_screen_holds_the_anchor_line_at_phone_width() {
    conforms_at(390.0, 844.0, false);
}

#[test]
fn every_list_screen_holds_the_anchor_line_at_phone_width_with_input_noise() {
    conforms_at(390.0, 844.0, true);
}

#[test]
fn hovering_a_row_does_not_move_the_list() {
    let builds = lists()
        .into_iter()
        .map(|l| (l.name, l.build, l.cursor))
        .collect::<Vec<_>>();
    for (name, build, cursor) in builds {
        for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
            let mut a = build();
            let mut st = stage();
            for _ in 0..6 {
                rest(&mut a, &mut st, w, h);
                a.press(Key::Down);
            }
            rest(&mut a, &mut st, w, h);
            let at =
                selected(&a, cursor).unwrap_or_else(|| panic!("{name} {w}x{h}: nothing selected"));
            let lay = Layout::new(w, h, 0);
            let mut others: Vec<(usize, usize)> = a
                .focus_cells()
                .into_iter()
                .filter(|&(r, c)| {
                    (r, c) != at
                        && a.slot_rect(r, c)
                            .is_some_and(|q| q.center().1 > 0.0 && q.center().1 < lay.h)
                })
                .collect();
            others.sort_by_key(|&(r, _)| r == at.0);
            let (r, c) = *others
                .first()
                .unwrap_or_else(|| panic!("{name} {w}x{h}: no cell to hover"));
            let before = a.slot_rect(r, c).unwrap();
            let to = a.slot_center(r, c).unwrap();
            a.input(Event::PointerMoved(Point {
                x: to.x + 2.0,
                y: to.y,
            }));
            a.input(Event::PointerMoved(to));
            rest(&mut a, &mut st, w, h);
            let after = a.slot_rect(r, c);
            assert!(
                after.is_some_and(|q| (q.y - before.y).abs() < 1.0),
                "{name} {w}x{h}: hovering row {r} moved it from {before:?} to {after:?}"
            );
        }
    }
}

#[test]
fn every_screen_that_scrolls_to_focus_is_registered() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let calls = [
        "scroll_target(",
        "follow_rows(",
        "follow_span(",
        "show_following(",
        ".reveal(",
    ];
    let covered: Vec<&str> = lists()
        .iter()
        .flat_map(|l| l.sources.iter().copied())
        .chain(COVERED_ELSEWHERE.iter().map(|e| e.0))
        .chain(
            (!cfg!(feature = "os"))
                .then_some([
                    "view_network/paint.rs",
                    "view_setup/mod.rs",
                    "view_setup/paint.rs",
                ])
                .into_iter()
                .flatten(),
        )
        .collect();
    let mut dirs = vec![src.clone()];
    let mut missing = Vec::new();
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let name = path
                .strip_prefix(&src)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if calls.iter().any(|c| text.contains(c)) && !covered.contains(&name.as_str()) {
                missing.push(name);
            }
        }
    }
    assert!(
        missing.is_empty(),
        "no anchor conformance entry: {missing:?}"
    );
}
