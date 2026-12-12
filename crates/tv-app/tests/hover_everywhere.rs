use std::path::Path;
use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;
use tv_core::focus::Key;
use tv_core::geom::Rect;
use tv_core::input::{Event, Point};
use tv_core::media::{FrontendRow, MediaId, SignalReading};

const W: f32 = 1280.0;
const H: f32 = 720.0;

struct Entry {
    view: &'static str,
    how: &'static str,
    open: fn() -> App,
}

const NO_LIST: [&str; 4] = ["view_details", "view_scan", "view_channels", "view_fixmatch"];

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
                c.events.push(EpgEvent::new(t, t + 1800, &format!("Programme {i} {t}")));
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
    std::fs::create_dir_all(tv_app::app_log::log_dir(&d)).unwrap();
    let mut text = String::new();
    for i in 0..260 {
        text.push_str(&format!(
            "2026-12-12T18:{:02}:{:02}.{:03}Z INFO tv_app::playback [main] line {i}\n",
            i / 60,
            i % 60,
            i
        ));
    }
    std::fs::write(tv_app::app_log::log_path(&d), text).unwrap();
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
    a.book = Book::on_disk(Path::new(&dir).to_path_buf(), Arc::new(MemoryCredentials::default()));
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
    use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs};
    let dir = std::env::temp_dir().join(format!("tvb-hover-setup-{}", std::process::id()));
    let jelly = FakeBackend::new().with_found(
        (0..9)
            .map(|i| fake_found(&format!("Server {i}"), &format!("http://192.168.1.{}:8096", 20 + i)))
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
    let t = std::time::Instant::now();
    while a.setup_editor().is_none_or(|e| e.detected().len() < 9)
        && t.elapsed() < std::time::Duration::from_secs(20)
    {
        a.step(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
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

const TABLE: &[Entry] = &[
    Entry { view: "view_home", how: "Home tab rows", open: || tab(Destination::Home) },
    Entry { view: "view_library", how: "Movies tab, wheel and pointer over the grid rows", open: || tab(Destination::Movies) },
    Entry { view: "view_library", how: "Shows tab", open: || tab(Destination::Shows) },
    Entry { view: "view_library", how: "Library tab", open: || tab(Destination::Library) },
    Entry { view: "view_live", how: "Live tab with 120 channels", open: live },
    Entry { view: "view_search", how: "Search tab with a query typed", open: search },
    Entry { view: "view_settings", how: "Settings tab, category list", open: || tab(Destination::Settings) },
    Entry { view: "view_settings", how: "Settings tab, a long category page", open: settings_long },
    Entry { view: "view_tuner", how: "Settings, Tuner status panel with 16 rows", open: tuner },
    Entry { view: "view_logs", how: "Settings, Logs panel with 260 lines", open: logs },
    Entry { view: "view_metadata", how: "Settings, Metadata panel", open: metadata },
    Entry { view: "view_sources", how: "Settings, Add source editor", open: sources },
    Entry { view: "view_setup", how: "First boot setup with 9 found servers", open: setup },
    Entry { view: "view_network", how: "Settings, Network (os feature)", open: network },
];

fn views_in_source() -> Vec<String> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out: Vec<String> = std::fs::read_dir(src)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().trim_end_matches(".rs").to_string())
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
    let listed: Vec<&str> = TABLE.iter().map(|e| e.view).collect();
    let missing: Vec<String> = views_in_source()
        .into_iter()
        .filter(|v| !listed.contains(&v.as_str()) && !NO_LIST.contains(&v.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "these views have no entry in the hover walk, add one (or to NO_LIST with a reason): {missing:?}"
    );
}

#[test]
fn hovering_over_any_list_never_moves_it() {
    let mut st = stage();
    let mut failures = Vec::new();
    for e in TABLE {
        let mut a = (e.open)();
        frames(&mut a, &mut st, 4);
        let mut calm = 0;
        let mut last = cells(&a);
        let patience = if matches!(e.view, "view_setup" | "view_home") { 240 } else { 4 };
        for _ in 0..patience {
            frames(&mut a, &mut st, 1);
            if e.view == "view_setup" {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let now = cells(&a);
            calm = if same(&last, &a).is_ok() && now.len() == last.len() { calm + 1 } else { 0 };
            last = now;
            if calm >= 20 {
                break;
            }
        }
        if e.view == "view_setup" {
            let t = std::time::Instant::now();
            while t.elapsed() < std::time::Duration::from_secs(1) {
                frames(&mut a, &mut st, 1);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        let before = cells(&a);
        if before.len() < 2 {
            failures.push(format!("{} ({}): fewer than two rows on screen", e.view, e.how));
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
                        move_to(&mut a, Point { x: p.x + step as f32, y: p.y });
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
    assert!(failures.is_empty(), "{} lists scrolled on hover:\n{}", failures.len(), failures.join("\n"));
}
