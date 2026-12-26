use std::path::Path;
use std::sync::Arc;

mod registry;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Event, KeyName, Mods, Point, TouchPhase};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;
use tv_core::media::{FrontendRow, MediaId, SignalReading};

const W: f32 = 1280.0;
const H: f32 = 720.0;

struct Entry {
    view: &'static str,
    how: &'static str,
    open: fn() -> App,
}

const NO_LIST: [(&str, &str); 1] = [(
    "view_fixmatch",
    "its candidate rows come from a metadata search job that the harness cannot fill without a live metadata service",
)];

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn frames(a: &mut App, st: &mut Stage, n: usize) {
    for _ in 0..n {
        a.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, W, H);
        a.step(1.0 / 60.0);
    }
}

fn row(i: u32) -> FrontendRow {
    FrontendRow {
        index: i,
        name: format!("Tuner {i}"),
        kind: "DVB-S2".into(),
        in_use: false,
        freq_mhz: 10847,
        reading: SignalReading {
            locked: true,
            strength: 60,
            quality: 70,
        },
    }
}

fn stress() -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a
}

fn tab(d: Destination) -> App {
    let mut a = stress();
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn settings_long() -> App {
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

fn search() -> App {
    let mut a = tab(Destination::Search);
    a.input(Event::Text("a".into()));
    a.settle(1.5);
    a
}

fn live() -> App {
    use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
    let t0: i64 = 1_800_000_000;
    let chans: Vec<EpgChannel> = (1..=120)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("demo", format!("channel-{i}")),
                i as u32,
                &format!("Channel {i}"),
            );
            let mut t = t0 - 3600;
            while t < t0 + 86400 {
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
    a.open_live_with_model(EpgModel::new(chans, t0 + 600, 3 * 3600));
    a.settle(0.3);
    a
}

fn tuner() -> App {
    let mut a = stress();
    a.open_tuner_with(vec![("Box".into(), (0..16).map(row).collect())]);
    a
}

fn logs() -> App {
    let d = std::env::temp_dir().join(format!("tvb-hover-logs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(tv_app::logging::log_dir(&d)).unwrap();
    let mut text = String::new();
    for i in 0..260 {
        text.push_str(&format!(
            "2026-12-12T18:{:02}:{:02}.{:03}Z INFO tv_app::playback [main] line {i}\n",
            i / 60,
            i % 60,
            i
        ));
    }
    std::fs::write(tv_app::logging::log_path(&d), text).unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(d));
    let mut a = stress();
    a.open_tab(Destination::Settings.index());
    a.settle(0.4);
    a.go_to_settings_row(Pref::Logs);
    a.press(Key::Select);
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    a.settle(0.3);
    a
}

fn share() -> App {
    let mut a = tab(Destination::Settings);
    a.open_share(tv_app::view_share::Discovery::Known(Vec::new()));
    let mut st = stage();
    tv_wait::until("the share page to list its rows", || {
        frames(&mut a, &mut st, 1);
        a.share_address().is_some() && cells(&a).len() >= 2
    });
    a
}

fn about() -> App {
    let mut a = stress();
    a.open_about(tv_app::view_about::Page::Licences);
    a
}

fn playback_options() -> App {
    let options = (0..24)
        .map(|i| lumina_video_core::playback_plan::PlanOption {
            stage: "audio route".into(),
            name: format!("Dolby Digital Plus, 6 channels, decode {i}"),
            state: lumina_video_core::playback_plan::OptionState::Alternative,
            reason: "ranked below the chosen route".into(),
            cost: None,
        })
        .collect::<Vec<_>>();
    let mut a = stress();
    a.use_planner(Arc::new(move |_| Ok(options.clone())));
    a.open_playback_options(tv_core::media::MediaItem::new(
        tv_core::media::MediaId::new("demo", "s-long"),
        tv_core::media::MediaKind::Movie,
        "Evening Orchestra",
    ));
    tv_wait::until("the playback options to load", || {
        a.step(1.0 / 60.0);
        !a.panel_busy()
    });
    assert_eq!(a.panel_rows().len(), 24);
    a
}

fn metadata() -> App {
    let mut a = stress();
    a.open_metadata();
    a
}

fn sources() -> App {
    use tv_core::registry::MemoryCredentials;
    use tv_core::sources::Book;
    let dir = std::env::temp_dir().join(format!("tvb-hover-src-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut a = App::stress();
    a.book = Book::on_disk(
        Path::new(&dir).to_path_buf(),
        Arc::new(MemoryCredentials::default()),
    );
    a.wait_loaded();
    a.open_tab(Destination::Settings.index());
    a.settle(0.3);
    a.press(Key::Down);
    a.settle(1.0);
    let add_row = a.settings_provider_rows() - 1;
    for _ in 0..100 {
        let now = a.focused().unwrap().0;
        if now == add_row {
            break;
        }
        a.press(if now < add_row { Key::Down } else { Key::Up });
    }
    a.press(Key::Select);
    assert!(a.in_sources());
    a
}

fn setup() -> App {
    use tv_app::setup_boot;
    use tv_core::setup::fakes::{
        FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs,
    };
    let dir = std::env::temp_dir().join(format!("tvb-hover-setup-{}", std::process::id()));
    let jelly = FakeBackend::new().with_found(
        (0..9)
            .map(|i| {
                fake_found(
                    &format!("Server {i}"),
                    &format!("http://192.168.1.{}:8096", 20 + i),
                )
            })
            .collect(),
    );
    let conns = fake_connectors(
        Arc::new(jelly),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = setup_boot::runner(Arc::new(FakeNetwork::wired()), conns.clone(), dir.clone());
    let factory = setup_boot::factory(fake_specs(), conns, dir);
    let mut a = App::new();
    a.begin_setup(runner, factory);
    tv_wait::until("nine detected sources", || {
        a.step(1.0 / 60.0);
        a.setup_editor().is_some_and(|e| e.detected().len() >= 9)
    });
    for _ in 0..9 {
        a.press(Key::Up);
        a.step(1.0 / 60.0);
    }
    assert_eq!(a.setup_selected(), Some(0), "the picker starts at its top");
    a
}

#[cfg(feature = "os")]
fn network() -> App {
    let mut a = stress();
    a.open_tab(Destination::Settings.index());
    a.wait_loaded();
    a.open_network();
    a.settle(0.5);
    a
}

#[cfg(not(feature = "os"))]
fn network() -> App {
    tuner()
}

#[cfg(feature = "os")]
fn power() -> App {
    let mut a = stress();
    a.open_tab(Destination::Settings.index());
    a.wait_loaded();
    a.open_power_menu_at(std::env::temp_dir().join("tvb-hover-power-none"));
    a.settle(0.5);
    a
}

#[cfg(not(feature = "os"))]
fn power() -> App {
    tuner()
}

fn scan() -> App {
    use tv_providers::tuner::book::Kind;
    use tv_providers::tuner::mpegts::Polarisation;
    use tv_providers::tuner::progress::{Board, FoundService, Phase};
    use tv_providers::tuner::{Reading, Tune};
    let tune = |mhz: u32| Tune::satellite(mhz * 1000, Polarisation::Vertical, 23_000, true);
    let mut b = Board::new(0, 2500);
    let mut lines = Vec::new();
    for i in 0..14u32 {
        let mhz = 10_773 + i * 37;
        b.begin(&tune(mhz), i as u64 * 4000);
        b.signal(
            Some(Reading {
                locked: true,
                strength: 71,
                quality: 64,
            }),
            i as u64 * 4000 + 200,
        );
        b.services(
            (0..3)
                .map(|k| FoundService {
                    key: format!("{mhz}:{k}"),
                    name: format!("Channel {mhz} {k}"),
                    number: 0,
                    kind: Kind::Tv,
                    encrypted: false,
                    hd: k == 0,
                    freq_khz: mhz * 1000,
                    service_id: 100 + k,
                    pids: vec![0, 256, 257],
                })
                .collect(),
        );
        b.finish(false, 3, None, i as u64 * 4000 + 3500);
        lines.push((mhz * 1000, "3 new services".to_string()));
    }
    b.phase = Phase::Finished;
    let done = lines.len() as u32;
    let view = tv_providers::tuner::connector::ScanView {
        generation: 1,
        running: false,
        phase: Phase::Finished,
        done,
        total: done,
        found: b.found.len() as u32,
        label: String::new(),
        lines: Arc::new(lines),
        error: None,
        error_detail: None,
        board: b,
        rev: 1,
        now_ms: 60_000,
    };
    let mut a = stress();
    a.open_scan_showing(view);
    a
}

fn details() -> App {
    let mut a = stress();
    let mut item = tv_core::media::MediaItem::new(
        MediaId::new("demo", "show"),
        tv_core::media::MediaKind::Show,
        "A show with many seasons",
    );
    item.overview = Some("x".into());
    a.open_details_item(item);
    a
}

const TABLE: &[Entry] = &[
    Entry {
        view: "view_home",
        how: "Home tab rows",
        open: || tab(Destination::Home),
    },
    Entry {
        view: "view_library",
        how: "Movies tab, wheel and pointer over the grid rows",
        open: || tab(Destination::Movies),
    },
    Entry {
        view: "view_library",
        how: "Shows tab",
        open: || tab(Destination::Shows),
    },
    Entry {
        view: "view_library",
        how: "Library tab",
        open: || tab(Destination::Library),
    },
    Entry {
        view: "view_live",
        how: "Live tab with 120 channels",
        open: live,
    },
    Entry {
        view: "view_search",
        how: "Search tab with a query typed",
        open: search,
    },
    Entry {
        view: "view_settings",
        how: "Settings tab, category list",
        open: || tab(Destination::Settings),
    },
    Entry {
        view: "view_settings",
        how: "Settings tab, a long category page",
        open: settings_long,
    },
    Entry {
        view: "view_tuner",
        how: "Settings, Tuner status panel with 16 rows",
        open: tuner,
    },
    Entry {
        view: "view_logs",
        how: "Settings, Logs panel with 260 lines",
        open: logs,
    },
    Entry {
        view: "view_power",
        how: "Settings, Power menu",
        open: power,
    },
    Entry {
        view: "view_about",
        how: "Settings, About licences panel",
        open: about,
    },
    Entry {
        view: "view_share",
        how: "Settings, Share sources page",
        open: share,
    },
    Entry {
        view: "view_playback_options",
        how: "Details, Playback options panel with 24 options",
        open: playback_options,
    },
    Entry {
        view: "view_metadata",
        how: "Settings, Metadata panel",
        open: metadata,
    },
    Entry {
        view: "view_sources",
        how: "Settings, Add source editor",
        open: sources,
    },
    Entry {
        view: "view_scan",
        how: "Tuner scan result lists",
        open: scan,
    },
    Entry {
        view: "view_details",
        how: "Details screen buttons",
        open: details,
    },
    Entry {
        view: "view_setup",
        how: "First boot setup with 9 found servers",
        open: setup,
    },
    Entry {
        view: "view_network",
        how: "Settings, Network (os feature)",
        open: network,
    },
];

fn views_in_source() -> Vec<String> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out: Vec<String> = std::fs::read_dir(src)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| {
            e.file_name()
                .to_string_lossy()
                .trim_end_matches(".rs")
                .to_string()
        })
        .filter(|n| n.starts_with("view_"))
        .collect();
    out.sort();
    out.dedup();
    out
}

fn is_home(a: &App) -> bool {
    a.destination() == Destination::Home
}

fn cells(a: &App) -> Vec<((usize, usize), Rect)> {
    a.focus_cells()
        .into_iter()
        .filter(|(r, _)| !(*r == 1 && a.focused().is_some() && is_home(a)))
        .filter_map(|(r, c)| a.slot_rect(r, c).map(|rect| ((r, c), rect)))
        .collect()
}

fn same(before: &[((usize, usize), Rect)], a: &App) -> Result<(), String> {
    for ((r, c), rect) in before {
        if let Some(now) = a.slot_rect(*r, *c)
            && (now.y - rect.y).abs() > 0.5
        {
            return Err(format!("cell {r},{c} moved from {rect:?} to {now:?}"));
        }
    }
    Ok(())
}

fn move_to(a: &mut App, p: Point) {
    a.input(Event::PointerMoved(p));
}

#[test]
fn every_view_module_with_rows_is_in_the_hover_table() {
    let listed: Vec<String> = TABLE
        .iter()
        .map(|e| e.view.to_string())
        .chain(NO_LIST.iter().map(|(n, _)| n.to_string()))
        .collect();
    let n = registry::assert_covered(
        "views with rows in the hover walk",
        views_in_source(),
        listed,
    );
    assert!(n >= 10, "{n}");
}

fn drive_input(a: &mut App, st: &mut Stage, p: Point) {
    move_to(a, p);
    frames(a, st, 2);
    for phase in [TouchPhase::Started, TouchPhase::Moved, TouchPhase::Ended] {
        a.input(Event::Touch {
            id: 1,
            phase,
            at: p,
        });
        frames(a, st, 1);
    }
    for k in [
        KeyName::Down,
        KeyName::Up,
        KeyName::Left,
        KeyName::Right,
        KeyName::Escape,
    ] {
        for down in [true, false] {
            a.input(Event::Key {
                key: k,
                down,
                mods: Mods::default(),
                repeat: false,
            });
        }
        frames(a, st, 1);
    }
    for _ in 0..30 {
        a.input(Event::Wheel {
            dx: 0.0,
            dy: 400.0,
            lines: false,
            mods: Mods::default(),
        });
        frames(a, st, 1);
    }
}

const STATES: &[&str] = &[
    "rest",
    "scrolled to the end",
    "keyboard open",
    "panel open",
    "playing",
    "modal",
];

fn enter_state(a: &mut App, st: &mut Stage, state: &str) {
    match state {
        "scrolled to the end" => {
            for _ in 0..40 {
                a.input(Event::Wheel {
                    dx: 0.0,
                    dy: 600.0,
                    lines: false,
                    mods: Mods::default(),
                });
                frames(a, st, 1);
            }
        }
        "keyboard open" => a.open_tab(Destination::Search.index()),
        "panel open" => a.open_tuner_with(vec![("Box".into(), (0..16).map(row).collect())]),
        "playing" => a.start_playback_for_scene(MediaId::new("demo", "channel-1")),
        "modal" => {
            let mut item = tv_core::media::MediaItem::new(
                MediaId::new("demo", "show"),
                tv_core::media::MediaKind::Show,
                "A show",
            );
            item.overview = Some("x".into());
            a.open_details_item(item);
        }
        _ => {}
    }
    frames(a, st, 6);
}

#[test]
#[cfg_attr(windows, ignore = "over 60 s on Windows, issue 3346")]
fn every_view_module_takes_key_pointer_and_touch_in_every_state() {
    let table_views: Vec<String> = TABLE.iter().map(|e| e.view.to_string()).collect();
    registry::assert_present(
        "views covered by the state walk",
        views_in_source()
            .into_iter()
            .filter(|v| !NO_LIST.iter().any(|(n, _)| n == v)),
        table_views,
    );
    let mut st = stage();
    let mut failures = Vec::new();
    for state in STATES {
        for e in TABLE.iter() {
            let mut a = (e.open)();
            frames(&mut a, &mut st, 4);
            enter_state(&mut a, &mut st, state);
            let p = a
                .focus_cells()
                .last()
                .and_then(|(r, c)| a.slot_center(*r, *c))
                .unwrap_or(Point { x: 640.0, y: 400.0 });
            drive_input(&mut a, &mut st, p);
            if *state != "playing" && a.focus_cells().is_empty() {
                failures.push(format!("{} in state {state}: nothing left to hit", e.view));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_screen_in_the_table_takes_key_pointer_and_touch_through_the_router() {
    let mut st = stage();
    let mut failures = Vec::new();
    for e in TABLE {
        let mut a = (e.open)();
        frames(&mut a, &mut st, 6);
        let cells = a.focus_cells();
        if cells.is_empty() {
            failures.push(format!("{} ({}): no hit cells", e.view, e.how));
            continue;
        }
        let last = *cells.last().unwrap();
        let Some(p) = a.slot_center(last.0, last.1) else {
            failures.push(format!("{} ({}): last cell has no centre", e.view, e.how));
            continue;
        };
        move_to(&mut a, p);
        frames(&mut a, &mut st, 2);
        if a.focused().is_some() && !is_flow_view(e.view) && a.focused() != Some(last) {
            failures.push(format!(
                "{} ({}): pointer hover did not focus {last:?}",
                e.view, e.how
            ));
        }
        for phase in [TouchPhase::Started, TouchPhase::Moved, TouchPhase::Ended] {
            a.input(Event::Touch {
                id: 1,
                phase,
                at: p,
            });
            frames(&mut a, &mut st, 1);
        }
        for k in [KeyName::Down, KeyName::Up] {
            for down in [true, false] {
                a.input(Event::Key {
                    key: k,
                    down,
                    mods: Mods::default(),
                    repeat: false,
                });
            }
            frames(&mut a, &mut st, 1);
        }
        if a.focus_cells().is_empty() {
            failures.push(format!(
                "{} ({}): input emptied the hit list",
                e.view, e.how
            ));
        }
    }
    failures.sort();
    failures.dedup();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn is_flow_view(view: &str) -> bool {
    matches!(
        view,
        "view_setup"
            | "view_sources"
            | "view_network"
            | "view_tuner"
            | "view_logs"
            | "view_power"
            | "view_about"
            | "view_metadata"
            | "view_scan"
            | "view_fixmatch"
            | "view_playback_options"
            | "view_share"
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum BackResult {
    FocusesMenu,
    ClosesView,
}

fn back_expectation(view: &str) -> BackResult {
    match view {
        "view_home" | "view_library" | "view_live" | "view_search" | "view_settings" => {
            BackResult::FocusesMenu
        }
        _ => BackResult::ClosesView,
    }
}

fn still_open(a: &App, view: &str) -> bool {
    match view {
        "view_details" => a.details_open() > 0,
        "view_setup" => a.in_setup(),
        "view_sources" => a.in_sources(),
        "view_network" => a.network_open() || a.panel_open(),
        _ => a.panel_open(),
    }
}

fn selection(a: &App) -> (Option<(usize, usize)>, Option<usize>, usize) {
    (a.focused(), a.setup_selected(), a.panel_selected())
}

fn press_key(a: &mut App, st: &mut Stage, k: KeyName) {
    for down in [true, false] {
        a.input(Event::Key {
            key: k,
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
    frames(a, st, 2);
}

#[test]
fn every_screen_answers_each_key_with_its_own_expectation() {
    let mut st = stage();
    let mut failures = Vec::new();
    for e in TABLE {
        let mut a = (e.open)();
        frames(&mut a, &mut st, 6);
        let flow = is_flow_view(e.view);
        let start = selection(&a);
        let mut moved = false;
        let mut emptied = false;
        for k in [
            KeyName::Down,
            KeyName::Down,
            KeyName::Right,
            KeyName::Down,
            KeyName::Up,
            KeyName::Left,
            KeyName::Down,
        ] {
            press_key(&mut a, &mut st, k);
            moved |= selection(&a) != start;
            emptied |= a.focus_cells().is_empty() && a.panel_selected() == 0 && !a.panel_open();
        }
        if !moved && !matches!(e.view, "view_logs" | "view_about") {
            failures.push(format!(
                "{} ({}): arrow keys moved nothing from {start:?}",
                e.view, e.how
            ));
        }
        if emptied {
            failures.push(format!(
                "{} ({}): arrow keys emptied the hit list",
                e.view, e.how
            ));
        }
        for _ in 0..4 {
            let done = match back_expectation(e.view) {
                BackResult::FocusesMenu => a.region() == tv_app::nav::Region::Menu,
                BackResult::ClosesView => !still_open(&a, e.view),
            };
            if done {
                break;
            }
            press_key(&mut a, &mut st, KeyName::Escape);
            frames(&mut a, &mut st, 40);
        }
        match back_expectation(e.view) {
            BackResult::FocusesMenu => {
                if a.region() != tv_app::nav::Region::Menu {
                    failures.push(format!(
                        "{} ({}): Back left the region at {:?}, wanted the menu",
                        e.view,
                        e.how,
                        a.region()
                    ));
                }
            }
            BackResult::ClosesView => {
                if still_open(&a, e.view) && !(flow && e.view == "view_setup") {
                    failures.push(format!(
                        "{} ({}): Back did not close the view",
                        e.view, e.how
                    ));
                }
            }
        }
    }
    failures.sort();
    failures.dedup();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn hovering_over_any_list_never_moves_it() {
    let mut st = stage();
    let mut failures = Vec::new();
    for e in TABLE {
        let mut a = (e.open)();
        frames(&mut a, &mut st, 4);
        tv_wait::until("the detection to finish", || {
            frames(&mut a, &mut st, 1);
            !a.sources_editor().is_some_and(|ed| ed.is_detecting())
        });
        frames(&mut a, &mut st, 4);
        let mut calm = 0;
        let mut last = cells(&a);
        let patience = if matches!(e.view, "view_setup" | "view_home") {
            240
        } else {
            4
        };
        for _ in 0..patience {
            frames(&mut a, &mut st, 1);
            if e.view == "view_setup" {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let now = cells(&a);
            calm = if same(&last, &a).is_ok() && now.len() == last.len() {
                calm + 1
            } else {
                0
            };
            last = now;
            if calm >= 20 {
                break;
            }
        }
        if e.view == "view_setup" {
            tv_wait::until("the setup work to finish", || {
                frames(&mut a, &mut st, 1);
                !a.setup_editor().is_some_and(|e| e.detected().len() < 9)
            });
        }
        let before = cells(&a);
        if before.len() < 2 {
            failures.push(format!(
                "{} ({}): fewer than two rows on screen",
                e.view, e.how
            ));
            continue;
        }
        let points: Vec<Point> = before
            .iter()
            .filter_map(|((r, c), _)| a.slot_center(*r, *c))
            .collect();
        for round in 0..2 {
            for p in &points {
                if round == 1 {
                    for step in 0..4 {
                        move_to(
                            &mut a,
                            Point {
                                x: p.x + step as f32,
                                y: p.y,
                            },
                        );
                        frames(&mut a, &mut st, 1);
                    }
                }
                move_to(&mut a, *p);
                frames(&mut a, &mut st, 6);
                if let Err(m) = same(&before, &a) {
                    failures.push(format!("{} ({}): {m}", e.view, e.how));
                    break;
                }
            }
        }
        let (top, bottom) = points
            .iter()
            .fold((f32::MAX, f32::MIN), |(t, b), p| (t.min(p.y), b.max(p.y)));
        let x = points[0].x;
        for step in 0..=24 {
            let y = top + (bottom - top) * step as f32 / 24.0;
            move_to(&mut a, Point { x, y });
            frames(&mut a, &mut st, 2);
        }
        frames(&mut a, &mut st, 60);
        if let Err(m) = same(&before, &a) {
            failures.push(format!("{} ({}) sweep: {m}", e.view, e.how));
        }
    }
    failures.sort();
    failures.dedup();
    assert!(
        failures.is_empty(),
        "{} lists scrolled on hover:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
