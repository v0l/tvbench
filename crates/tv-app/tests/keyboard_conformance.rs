use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

mod registry;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::Event;
#[cfg(any(feature = "desktop", feature = "ios"))]
use glass_bench_core::input::{KeyName, Mods};
use tv_app::app::App;
use tv_app::device_input::{EventSource, InputRouter};
use tv_app::stage::Stage;
use tv_core::remote::{EV_KEY, EvdevDecoder};
use tv_core::setup::keyboard::{action_cells, cols, letter_rows};

use crate::keyboard_layout::{SIZES, gap, open_search, paint, setup_app, stage, temp};

struct Entry {
    name: &'static str,
    open: fn() -> App,
    shape: fn() -> Vec<usize>,
    sources: &'static [&'static str],
    start: (usize, usize),
}

fn board() -> Vec<usize> {
    let mut rows = vec![cols(); letter_rows()];
    rows.push(action_cells().len());
    rows
}

fn search_shape() -> Vec<usize> {
    vec![7; 4]
}

fn focus(app: &App) -> Option<(usize, usize)> {
    app.osk_focus().or_else(|| app.focused())
}

fn open_setup_field() -> App {
    let dir = temp("conf-setup");
    let mut app = setup_app(&dir);
    for k in [Key::Right, Key::Right, Key::Select, Key::Select] {
        app.press(k);
        app.settle(0.3);
    }
    assert!(app.osk_focus().is_some(), "setup keyboard not open");
    app
}

fn open_sources_field() -> App {
    let dir = temp("conf-sources");
    let mut a = App::stress();
    a.book = tv_core::sources::Book::on_disk(
        dir,
        Arc::new(tv_core::registry::MemoryCredentials::default()),
    );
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
            .position(|r| r.row == tv_core::sources::editor::Row::Field("url"))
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
    assert!(a.osk_focus().is_some(), "sources keyboard not open");
    a
}

fn open_search_keys() -> App {
    let mut st = stage();
    let mut app = App::new();
    open_search(&mut app, &mut st, 1920.0, 1080.0);
    app
}

fn panel_row(a: &mut App, title: &str) {
    for _ in 0..40 {
        let rows = a.panel_rows();
        let at = rows
            .iter()
            .position(|r| r.title == title)
            .unwrap_or_else(|| panic!("no row {title}"));
        let now = a.panel_selected();
        if at == now {
            return;
        }
        a.press(if at > now { Key::Down } else { Key::Up });
    }
    panic!("cannot reach {title}");
}

fn open_metadata_key() -> App {
    let dir = std::env::temp_dir().join(format!("tvb-conf-meta-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(dir));
    let mut app = App::stress();
    app.open_tab(tv_app::nav::Destination::Settings.index());
    app.wait_loaded();
    app.open_metadata();
    app.settle(0.5);
    panel_row(&mut app, "TMDB read access token");
    app.press(Key::Select);
    assert!(app.osk_focus().is_some(), "metadata keyboard not open");
    app
}

fn open_fixmatch_id() -> App {
    let dir = std::env::temp_dir().join(format!("tvb-conf-fix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = tv_store::ConfigStore::open(&dir).unwrap();
    let library = tv_store::LibraryStore::open(&dir).unwrap();
    tv_core::metadata::enricher::set_mode(&config, "demo", tv_core::metadata::Mode::Tmdb).unwrap();
    let enricher = tv_core::metadata::enricher::Enricher::new(
        config,
        library,
        Arc::new(|_| None),
        tv_core::metadata::enricher::system_clock(),
    );
    let mut app = App::stress();
    app.wait_loaded();
    let item = tv_core::media::MediaItem::new(
        tv_core::media::MediaId::new("demo", "x"),
        tv_core::media::MediaKind::Movie,
        "Evening Orchestra (2023)",
    );
    app.open_fix_match_with(item, enricher);
    for _ in 0..200 {
        app.step(1.0 / 60.0);
        if !app.panel_busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    app.settle(0.5);
    panel_row(&mut app, "Enter a TMDB id");
    app.press(Key::Select);
    assert!(app.osk_focus().is_some(), "fix match keyboard not open");
    app
}

#[cfg(feature = "os")]
fn wait_for(a: &mut App, what: &str, ready: impl Fn(&App) -> bool) {
    let t = std::time::Instant::now();
    while !ready(a) && t.elapsed() < Duration::from_secs(20) {
        a.step(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(ready(a), "{what}");
}

#[cfg(feature = "os")]
fn open_setup_wifi() -> App {
    use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_specs};
    let dir = temp("conf-wifi");
    let conns = fake_connectors(
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = tv_app::setup_boot::runner(
        Arc::new(FakeNetwork::wireless("pw")),
        conns.clone(),
        dir.clone(),
    );
    let factory = tv_app::setup_boot::factory(fake_specs(), conns, dir);
    let mut a = App::new();
    a.begin_setup(runner, factory);
    let is = |a: &App, n: &str| {
        a.setup_screen()
            .is_some_and(|s| format!("{s:?}").starts_with(n))
    };
    wait_for(&mut a, "wifi list", |a| is(a, "WifiList"));
    a.press(Key::Select);
    wait_for(&mut a, "wifi password", |a| is(a, "WifiPassword"));
    a.settle(0.3);
    a
}

#[cfg(feature = "os")]
fn network_rig(backend: tv_core::netfake::FakeBackend) -> App {
    let mut a = App::new();
    a.env.net_backend = Arc::new(backend);
    a.wait_loaded();
    a.open_network();
    pump_network(&mut a);
    a
}

#[cfg(feature = "os")]
fn pump_network(a: &mut App) {
    for _ in 0..400 {
        a.step(1.0 / 60.0);
        let n = a.network().unwrap();
        if !n.is_loading() && !n.busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    a.step(1.0 / 60.0);
}

#[cfg(feature = "os")]
fn network_choose(a: &mut App, title: &str) {
    assert!(a.network_mut().unwrap().select_row(title), "no row {title}");
    a.press(Key::Select);
    pump_network(a);
}

#[cfg(feature = "os")]
fn open_network_wifi_password() -> App {
    let mut a = network_rig(tv_core::netfake::FakeBackend::wifi_only());
    network_choose(&mut a, "Wi-Fi");
    network_choose(&mut a, "Hollow Oak 5G");
    assert!(a.osk_focus().is_some());
    a
}

#[cfg(feature = "os")]
fn open_network_hostname() -> App {
    let mut a = network_rig(tv_core::netfake::FakeBackend::pi());
    network_choose(&mut a, "Device name");
    assert!(a.osk_focus().is_some());
    a
}

fn registry() -> Vec<Entry> {
    #[cfg_attr(not(feature = "os"), allow(unused_mut))]
    let mut all = vec![
        Entry {
            name: "search",
            open: open_search_keys,
            shape: search_shape,
            sources: &["view_search.rs"],
            start: (0, 0),
        },
        Entry {
            name: "first boot source field",
            open: open_setup_field,
            shape: board,
            sources: &[
                "tv-core/src/sources/editor.rs",
                "tv-core/src/setup/machine.rs",
            ],
            start: (1, 0),
        },
        Entry {
            name: "sources editor field",
            open: open_sources_field,
            shape: board,
            sources: &["tv-core/src/sources/editor.rs"],
            start: (1, 0),
        },
        Entry {
            name: "metadata key",
            open: open_metadata_key,
            shape: board,
            sources: &["view_metadata/mod.rs"],
            start: (1, 0),
        },
        Entry {
            name: "fix match id",
            open: open_fixmatch_id,
            shape: board,
            sources: &["view_fixmatch.rs"],
            start: (1, 0),
        },
    ];
    #[cfg(feature = "os")]
    all.extend([
        Entry {
            name: "first boot wifi password",
            open: open_setup_wifi,
            shape: board,
            sources: &["tv-core/src/setup/machine.rs"],
            start: (1, 0),
        },
        Entry {
            name: "network wifi password",
            open: open_network_wifi_password,
            shape: board,
            sources: &["view_network/actions.rs"],
            start: (1, 0),
        },
        Entry {
            name: "network device name",
            open: open_network_hostname,
            shape: board,
            sources: &["view_network/actions.rs"],
            start: (1, 0),
        },
    ]);
    all
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn keyboard_owners() -> BTreeSet<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    rust_files(&root.join("../tv-core/src"), &mut files);
    let mut owners = BTreeSet::new();
    for f in files {
        let name = f.to_string_lossy().replace('\\', "/");
        if name.ends_with("setup/keyboard.rs") || name.contains("_tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        let builds_keyboard = text.contains("Keyboard::qwerty(");
        let builds_key_grid = text.contains("fn key_row(");
        if builds_keyboard || builds_key_grid {
            let short = name.rsplit_once("/src/").map(|x| x.1).unwrap_or(&name);
            let crate_dir = if name.contains("tv-core/src") {
                "tv-core/src/"
            } else {
                ""
            };
            owners.insert(format!("{crate_dir}{short}"));
        }
    }
    owners
}

#[test]
fn every_file_that_builds_a_keyboard_is_in_the_conformance_registry() {
    let mut all_known: Vec<String> = registry()
        .iter()
        .flat_map(|e| e.sources.iter().map(|s| s.to_string()))
        .collect();
    all_known.push("view_network/actions.rs".into());
    all_known.push("tv-core/src/setup/machine.rs".into());
    let n = registry::assert_covered("keyboards", keyboard_owners(), all_known);
    assert!(n >= 5, "{n}");
}

fn centre_x(r: &Rect) -> f32 {
    r.x + r.w / 2.0
}

fn nearest(drawn: &[Rect], x: f32) -> usize {
    (0..drawn.len())
        .min_by(|a, b| gap(&drawn[*a], x).partial_cmp(&gap(&drawn[*b], x)).unwrap())
        .unwrap()
}

fn reach(app: &mut App, row: usize, col: usize, cols: usize) {
    while focus(app).is_some_and(|f| f.0 > 0) {
        app.press(Key::Up);
    }
    for _ in 0..cols {
        app.press(Key::Left);
    }
    for _ in 0..col {
        app.press(Key::Right);
    }
    for _ in 0..row {
        app.press(Key::Down);
    }
}

fn check_every_move(entry: &Entry, app: &mut App, st: &mut Stage, w: f32, h: f32) {
    let shape = (entry.shape)();
    let widest = *shape.iter().max().unwrap();
    paint(app, st, w, h);
    let what = format!("{} {w}x{h}", entry.name);
    for row in 0..shape.len() - 1 {
        let below = row + 1;
        let drawn: Vec<Rect> = (0..shape[below])
            .map(|c| app.slot_rect(below, c).expect("drawn key"))
            .collect();
        for col in 0..shape[row] {
            reach(app, row, col, widest);
            assert_eq!(focus(app), Some((row, col)), "{what}: reach");
            let x = centre_x(&app.slot_rect(row, col).unwrap());
            let want = nearest(&drawn, x);
            app.press(Key::Down);
            assert_eq!(
                focus(app),
                Some((below, want)),
                "{what}: down from row {row} col {col}"
            );
            assert!(
                gap(&drawn[want], x) <= 0.5 * (drawn[want].w + 12.0),
                "{what}: row {row} col {col} lands away from its x"
            );
            app.press(Key::Up);
            assert_eq!(
                focus(app),
                Some((row, col)),
                "{what}: up after down from row {row} col {col}"
            );
        }
    }
}

#[test]
fn every_keyboard_keeps_its_column_between_rows_at_every_size() {
    let mut st = stage();
    for entry in registry() {
        for (w, h) in SIZES {
            let mut app = (entry.open)();
            check_every_move(&entry, &mut app, &mut st, w, h);
        }
    }
}

const WALK: [Key; 9] = [
    Key::Right,
    Key::Right,
    Key::Right,
    Key::Down,
    Key::Down,
    Key::Up,
    Key::Up,
    Key::Left,
    Key::Right,
];

fn trail_by_press(app: &mut App) -> Vec<(usize, usize)> {
    WALK.iter()
        .map(|k| {
            app.press(*k);
            focus(app).unwrap()
        })
        .collect()
}

fn feed(app: &mut App, events: Vec<Event>) {
    for e in events {
        app.input(e);
    }
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Vec<Event>>>);

impl EventSource for Fake {
    fn drain(&self) -> Vec<Event> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

fn evdev_code(k: Key) -> u16 {
    match k {
        Key::Up => 103,
        Key::Down => 108,
        Key::Left => 105,
        _ => 106,
    }
}

fn trail_by_evdev(app: &mut App) -> Vec<(usize, usize)> {
    let fake = Fake::default();
    let mut router = InputRouter::direct(Some(Box::new(fake.clone())));
    let mut dec = EvdevDecoder::new();
    let mut clock = 10.0;
    WALK.iter()
        .map(|k| {
            for value in [1, 0] {
                fake.0
                    .borrow_mut()
                    .extend(dec.feed(EV_KEY, evdev_code(*k), value));
                clock += 0.2;
                feed(app, router.poll(clock));
            }
            app.settle(0.05);
            focus(app).unwrap()
        })
        .collect()
}

#[cfg(any(feature = "desktop", feature = "ios"))]
fn trail_by_winit(app: &mut App) -> Vec<(usize, usize)> {
    use winit::keyboard::{Key as WKey, NamedKey};
    let mut router = InputRouter::new(None);
    let mut clock = 10.0;
    WALK.iter()
        .map(|k| {
            let named = match k {
                Key::Up => NamedKey::ArrowUp,
                Key::Down => NamedKey::ArrowDown,
                Key::Left => NamedKey::ArrowLeft,
                _ => NamedKey::ArrowRight,
            };
            let name = glass_bench::winit_keys::key_name(&WKey::Named(named));
            assert!(matches!(
                name,
                KeyName::Up | KeyName::Down | KeyName::Left | KeyName::Right
            ));
            for down in [true, false] {
                clock += 0.2;
                let events =
                    router.window_keyboard(name, down, false, Mods::default(), None, clock);
                feed(app, events);
            }
            app.settle(0.05);
            focus(app).unwrap()
        })
        .collect()
}

#[test]
fn the_real_key_paths_walk_every_keyboard_the_same_way_and_return_to_the_column() {
    for entry in registry() {
        let mut base = (entry.open)();
        let start = focus(&base).unwrap();
        assert_eq!(
            start, entry.start,
            "{}: the keyboard opens on its own start cell",
            entry.name
        );
        let by_press = trail_by_press(&mut base);
        println!("TRAIL {} start {:?} {:?}", entry.name, start, by_press);
        let mut direct = (entry.open)();
        assert_eq!(
            trail_by_evdev(&mut direct),
            by_press,
            "{} evdev path",
            entry.name
        );
        #[cfg(any(feature = "desktop", feature = "ios"))]
        {
            let mut window = (entry.open)();
            assert_eq!(
                trail_by_winit(&mut window),
                by_press,
                "{} winit path",
                entry.name
            );
        }
        let down_down = by_press[4];
        let up_up = by_press[6];
        assert_eq!(
            up_up.0, start.0,
            "{}: down down up up returns to the row",
            entry.name
        );
        assert_eq!(up_up.1, start.1 + 3, "{}: and the same column", entry.name);
        assert_ne!(down_down.0, up_up.0, "{}: the walk moved rows", entry.name);
    }
}

const PHONE: (f32, f32) = (390.0, 844.0);
const TV: (f32, f32) = (1280.0, 720.0);

fn caret_x(app: &mut App, st: &mut Stage, size: (f32, f32), what: &str) -> f32 {
    paint(app, st, size.0, size.1);
    app.field_caret_x()
        .unwrap_or_else(|| panic!("{what}: no field geometry"))
}

fn assert_space_moves_caret(entry: &Entry, size: (f32, f32), press: impl Fn(&mut App)) {
    let mut st = stage();
    let mut app = (entry.open)();
    let what = format!("{} {}x{}", entry.name, size.0, size.1);
    app.input(Event::Text("a".into()));
    let before = caret_x(&mut app, &mut st, size, &what);
    let text = app.field_text().unwrap();
    press(&mut app);
    let after = caret_x(&mut app, &mut st, size, &what);
    assert_eq!(
        app.field_text().unwrap(),
        format!("{text} "),
        "{what}: space inserted"
    );
    assert!(after > before + 1.0, "{what}: caret {before} then {after}");
    write_space_still(&mut app, &mut st, size, &entry.name_slug());
}

impl Entry {
    fn name_slug(&self) -> String {
        self.name.replace(' ', "_")
    }
}

fn write_space_still(app: &mut App, st: &mut Stage, size: (f32, f32), name: &str) {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, size.0, size.1);
    st.r.render(&p).unwrap();
    let (w, h, rgba) = st.r.read_rgba().unwrap();
    let path = Path::new(&dir).join(format!("space_{name}_{}x{}.png", size.0, size.1));
    glass_bench_render::image_out::write_png(&path, w, h, &rgba).unwrap();
}

#[cfg(any(feature = "desktop", feature = "ios"))]
fn window_space(app: &mut App) {
    use winit::keyboard::{Key as WKey, NamedKey};
    let mut router = InputRouter::new(None);
    let name = glass_bench::winit_keys::key_name(&WKey::Named(NamedKey::Space));
    assert_eq!(name, KeyName::Space);
    for (i, down) in [true, false].into_iter().enumerate() {
        let events = router.window_keyboard(
            name,
            down,
            false,
            Mods::default(),
            Some(" "),
            20.0 + i as f32,
        );
        feed(app, events);
    }
}

#[cfg(any(feature = "desktop", feature = "ios"))]
#[test]
fn a_trailing_space_from_the_window_keyboard_moves_the_caret_in_every_field() {
    let entries = registry();
    assert!(entries.len() >= 5, "{}", entries.len());
    for entry in &entries {
        for size in [TV, PHONE] {
            assert_space_moves_caret(entry, size, window_space);
        }
    }
}

#[test]
fn the_on_screen_space_key_moves_the_caret_in_every_keyboard_field() {
    let space = action_cells()
        .iter()
        .position(|c| *c == glass_bench_core::keyboard::Cell::Space)
        .unwrap();
    for entry in registry()
        .iter()
        .filter(|e| (e.shape)().len() == letter_rows() + 1)
    {
        for size in [TV, PHONE] {
            assert_space_moves_caret(entry, size, |app| {
                reach(app, letter_rows(), 0, cols());
                for _ in 0..action_cells().len() {
                    app.press(Key::Left);
                }
                for _ in 0..space {
                    app.press(Key::Right);
                }
                assert_eq!(focus(app), Some((letter_rows(), space)));
                app.press(Key::Select);
            });
        }
    }
}
