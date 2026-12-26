use std::sync::Arc;

mod registry;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Button, Event, Point};
use glass_bench_paint::{Item, Painter};
use glass_bench_render::Gpu;
use tv_app::app::{App, RemoteLink};
use tv_app::nav::Destination;
use tv_app::scenes::{Scene, enter, scenes};
use tv_app::stage::Stage;
use tv_remote::service::{Service, os_rng};

type TextBox = (String, f32, f32, f32, f32);

const SHAPES: [(f32, f32); 10] = [
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
    (5120.0, 1440.0),
    (1080.0, 1920.0),
    (1280.0, 800.0),
    (390.0, 844.0),
    (412.0, 900.0),
];

const FRAMES: [usize; 5] = [0, 1, 2, 4, 8];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scroll {
    Never,
    Vertical(&'static str),
    Rows(&'static str),
}

struct Entry {
    name: &'static str,
    clipped: bool,
    scroll: Scroll,
    focusable: bool,
    build: fn() -> App,
}

#[derive(Default, Debug)]
struct Tally {
    cells: usize,
    keyed: usize,
    hovered: usize,
    off_window: usize,
    pressed: usize,
    samples: usize,
}

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn overlaps(a: &TextBox, b: &TextBox) -> bool {
    let x = a.1 < b.1 + b.3 - 1.0 && b.1 < a.1 + a.3 - 1.0;
    let y = a.2 < b.2 + b.4 - 1.0 && b.2 < a.2 + a.4 - 1.0;
    x && y
}

fn with_back_pill(app: &App, mut boxes: Vec<TextBox>, s: f32) -> Vec<TextBox> {
    let Some(r) = app.back_control_rect() else {
        return boxes;
    };
    boxes.retain(|b| b.0 != "Back");
    boxes.push(("Back".into(), r.x * s, r.y * s, r.w * s, r.h * s));
    boxes
}

fn frame(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<TextBox> {
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, w, h);
    app.step(1.0 / 60.0);
    let boxes = drawn_text_boxes(&p);
    let s = tv_app::layout::Layout::new(w, h, 0).scale;
    let boxes = with_back_pill(app, boxes, s);
    let boxes = match app.phone_live() {
        Some(v) => clip_to_chips(boxes, v.chip_band, v.phone_scale()),
        None => boxes,
    };
    let area = match (app.live_view(), app.settings_view()) {
        (Some(v), _) => Some(v.geo.area),
        (None, Some(v)) => Some(glass_bench_core::geom::Rect::new(
            0.0,
            v.rows_top(),
            w / s,
            h / s,
        )),
        _ => None,
    };
    match area {
        Some(area) => {
            let s = app.phone_live().map_or(s, |v| v.phone_scale());
            let area =
                glass_bench_core::geom::Rect::new(area.x * s, area.y * s, area.w * s, area.h * s);
            boxes.into_iter().map(|b| clip_to_rows(b, area)).collect()
        }
        None => boxes,
    }
}

fn clip_to_chips(boxes: Vec<TextBox>, band: glass_bench_core::geom::Rect, k: f32) -> Vec<TextBox> {
    boxes
        .into_iter()
        .filter_map(|b| {
            let middle = b.2 + b.4 * 0.5;
            if middle < band.y * k || middle > band.bottom() * k {
                return Some(b);
            }
            let left = b.1.max(band.x * k);
            let right = (b.1 + b.3).min(band.right() * k);
            (right > left).then_some((b.0, left, b.2, right - left, b.4))
        })
        .collect()
}

fn drawn_text_boxes(p: &Painter) -> Vec<TextBox> {
    let clips = p.items.iter().filter_map(|i| match i {
        Item::Text(t) if t.visible() => Some(t.clip),
        _ => None,
    });
    p.text_boxes()
        .into_iter()
        .zip(clips)
        .map(|(b, clip)| {
            let top = b.2.max(clip.y);
            let bottom = (b.2 + b.4).min(clip.bottom());
            (b.0, b.1, top, b.3, bottom - top)
        })
        .collect()
}

fn clip_to_rows(b: TextBox, area: glass_bench_core::geom::Rect) -> TextBox {
    let inside_x = b.1 >= area.x - 1.0 && b.1 < area.right();
    if !inside_x || b.2 >= area.bottom() || b.2 + b.4 <= area.y {
        return b;
    }
    let top = b.2.max(area.y);
    let bottom = (b.2 + b.4).min(area.bottom());
    if top == b.2 && bottom == b.2 + b.4 {
        return b;
    }
    (b.0, b.1, top, b.3, bottom - top)
}

fn visible(boxes: Vec<TextBox>, w: f32, h: f32) -> Vec<TextBox> {
    boxes
        .into_iter()
        .filter(|b| b.1 >= -1.0 && b.1 + b.3 <= w + 1.0 && b.2 >= 0.0 && b.2 + b.4 <= h)
        .collect()
}

#[derive(Clone, Copy)]
struct Edges {
    chrome: bool,
    sides: bool,
    top: bool,
}

fn verify(
    what: &str,
    boxes: Vec<TextBox>,
    w: f32,
    h: f32,
    rows_from: f32,
    edges: Edges,
) -> Vec<String> {
    let mut out = Vec::new();
    for b in boxes
        .iter()
        .filter(|b| (edges.chrome && b.2 < rows_from) || edges.sides || edges.top)
    {
        let chrome = edges.chrome && b.2 < rows_from;
        if (b.1 < -1.0 && (chrome || edges.sides)) || (b.2 < -1.0 && (chrome || edges.top)) {
            out.push(format!(
                "{what} at {w}x{h}: {:?} starts outside the window at ({}, {})",
                b.0, b.1, b.2
            ));
        }
        if b.1 + b.3 > w + 1.0 && (chrome || edges.sides) {
            out.push(format!(
                "{what} at {w}x{h}: {:?} runs past the right edge ({} + {})",
                b.0, b.1, b.3
            ));
        }
    }
    let shown = visible(boxes, w, h);
    for (i, a) in shown.iter().enumerate() {
        for b in &shown[i + 1..] {
            if overlaps(a, b) {
                out.push(format!(
                    "{what} at {w}x{h}: {:?} at ({}, {}) overlaps {:?} at ({}, {})",
                    a.0, a.1, a.2, b.0, b.1, b.2
                ));
            }
        }
    }
    out
}

struct Ctx<'a> {
    name: &'a str,
    st: &'a mut Stage,
    w: f32,
    h: f32,
    rows_from: f32,
    scroll: Scroll,
    tally: Tally,
    failures: Vec<String>,
}

impl Ctx<'_> {
    fn always(&self) -> Edges {
        Edges {
            chrome: false,
            sides: !matches!(self.scroll, Scroll::Rows(_)),
            top: self.scroll == Scroll::Never,
        }
    }

    fn sample(&mut self, app: &mut App, state: &str, moving: bool) {
        let last = *FRAMES.last().unwrap();
        for i in 0..=last {
            let boxes = frame(app, self.st, self.w, self.h);
            if FRAMES.contains(&i) && !moving {
                let what = format!("{} {state} frame {i}", self.name);
                let edges = self.always();
                let found = verify(&what, boxes, self.w, self.h, self.rows_from, edges);
                self.failures.extend(found);
                self.tally.samples += 1;
            }
        }
        app.settle(0.5);
        for _ in 0..3 {
            frame(app, self.st, self.w, self.h);
        }
        let boxes = frame(app, self.st, self.w, self.h);
        let at_rest = state == "rest" || state.starts_with("hover") || state.starts_with("press");
        let edges = Edges {
            chrome: at_rest,
            ..self.always()
        };
        let found = verify(
            &format!("{} {state} settled", self.name),
            boxes,
            self.w,
            self.h,
            self.rows_from,
            edges,
        );
        self.failures.extend(found);
        self.tally.samples += 1;
    }
}

fn inside(app: &App, p: Point, w: f32, h: f32) -> bool {
    let _ = app;
    p.x >= 1.0 && p.y >= 1.0 && p.x <= w - 1.0 && p.y <= h - 1.0
}

fn check_states(
    what: &str,
    app: &mut App,
    st: &mut Stage,
    w: f32,
    h: f32,
    rows_from: f32,
    scroll: Scroll,
) -> (Tally, Vec<String>) {
    app.settle(0.5);
    for _ in 0..3 {
        frame(app, st, w, h);
    }
    let cells = app.focus_cells();
    let mut cx = Ctx {
        name: what,
        st,
        w,
        h,
        rows_from,
        scroll,
        tally: Tally {
            cells: cells.len(),
            ..Tally::default()
        },
        failures: Vec::new(),
    };
    cx.sample(app, "rest", false);

    let limit = cells.len() * 2 + 4;
    let mut horizontal = Key::Right;
    let mut stuck = 0;
    for _ in 0..limit {
        let before = app.focused();
        let key = if stuck >= 1 { Key::Down } else { horizontal };
        app.press(key);
        if key == Key::Down {
            horizontal = if horizontal == Key::Right {
                Key::Left
            } else {
                Key::Right
            };
            stuck = 0;
        } else if app.focused() == before {
            stuck += 1;
        }
        cx.sample(app, &format!("focus after {key:?}"), key == Key::Down);
        cx.tally.keyed += 1;
    }

    for (row, col) in cells.iter().copied() {
        let Some(at) = app.slot_center(row, col) else {
            cx.tally.off_window += 1;
            continue;
        };
        if !inside(app, at, w, h) {
            cx.tally.off_window += 1;
            continue;
        }
        app.input(Event::PointerMoved(Point {
            x: at.x + 0.5,
            y: at.y,
        }));
        app.input(Event::PointerMoved(at));
        cx.sample(app, &format!("hover {row},{col}"), false);
        cx.tally.hovered += 1;
        app.input(Event::PointerButton {
            button: Button::Left,
            down: true,
        });
        cx.sample(app, &format!("press {row},{col}"), false);
        app.input(Event::PointerMoved(Point {
            x: at.x + 40.0,
            y: at.y + 40.0,
        }));
        app.input(Event::PointerButton {
            button: Button::Left,
            down: false,
        });
        cx.tally.pressed += 1;
    }
    app.input(Event::PointerLeft);
    cx.sample(app, "pointer gone", false);

    let t = cx.tally;
    let failures = cx.failures;
    assert_eq!(
        t.hovered + t.off_window,
        t.cells,
        "{what} at {w}x{h}: every focus cell is hovered or off the window"
    );
    println!(
        "{what} at {w}x{h}: {} cells, {} keyed, {} hovered, {} pressed, {} off window, {} samples",
        t.cells, t.keyed, t.hovered, t.pressed, t.off_window, t.samples
    );
    (t, failures)
}

fn stress_app() -> App {
    tv_providers::lan::isolate(true);
    let mut app = App::stress();
    app.attach_remote(RemoteLink {
        service: Arc::new(Service::new(os_rng(), None)),
        url: "http://192.168.100.200:8095".into(),
    });
    app.wait_loaded();
    app
}

fn scene(name: &str) -> Scene {
    scenes().into_iter().find(|s| s.name == name).unwrap()
}

fn on_scene(name: &str) -> App {
    let mut app = stress_app();
    enter(&mut app, &scene(name)).unwrap();
    app
}

fn home() -> App {
    on_scene("home")
}
fn movies() -> App {
    on_scene("movies")
}
fn shows() -> App {
    on_scene("shows")
}
fn library() -> App {
    on_scene("library")
}
fn search() -> App {
    on_scene("search_results")
}
fn settings() -> App {
    on_scene("settings")
}
fn settings_subtitles() -> App {
    on_scene("settings_subtitles")
}
fn settings_updates() -> App {
    on_scene("settings_updates")
}
fn settings_category(cat: tv_app::settings_registry::CategoryId, tuner: bool) -> App {
    use tv_app::settings_registry as reg;
    let mut app = if tuner { with_tuner() } else { stress_app() };
    app.open_tab(Destination::Settings.index());
    app.settle(0.4);
    if let Some(first) = reg::category(cat).rows().next() {
        app.go_to_settings_row(first.id);
    }
    app
}

fn with_tuner() -> App {
    use tv_app::data::Data;
    use tv_core::registry::ProviderEntry;
    use tv_providers::tuner::provider::Tuner;
    use tv_providers::tuner::{FrontendCaps, System, TsStream, Tune, TunerBackend, TunerError};

    struct Idle;
    impl TunerBackend for Idle {
        fn kind(&self) -> &'static str {
            "idle"
        }
        fn describe(&self) -> Result<FrontendCaps, TunerError> {
            Ok(FrontendCaps {
                systems: vec![(System::DvbS2, 1)],
            })
        }
        fn open(&self, _: &Tune, _: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
            Err(TunerError::Busy)
        }
        fn stream_url(&self, _: &Tune, _: &[u16]) -> String {
            "http://127.0.0.1:1/".into()
        }
    }

    let dir = std::env::temp_dir().join(format!("tvb-state-tuner-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    tv_providers::tuner::book::set_dir(Some(dir));
    let mut r = tv_app::data::stress_registry();
    r.add_instance(
        ProviderEntry {
            id: "sat".into(),
            kind: "tuner".into(),
            enabled: true,
            name: Some("Dish".into()),
            url: None,
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(Tuner::new("sat", "Dish", Arc::new(Idle))),
    );
    let mut app = App::with_data(Data::new(r));
    app.attach_remote(RemoteLink {
        service: Arc::new(Service::new(os_rng(), None)),
        url: "http://192.168.100.200:8095".into(),
    });
    app.wait_loaded();
    app
}

macro_rules! category_scene {
    ($name:ident, $cat:ident, $tuner:expr) => {
        fn $name() -> App {
            settings_category(tv_app::settings_registry::CategoryId::$cat, $tuner)
        }
    };
}

category_scene!(settings_sources, Sources, true);
category_scene!(settings_picture, Picture, false);
category_scene!(settings_sound, Sound, false);
category_scene!(settings_subs, Subtitles, false);
category_scene!(settings_access, Accessibility, false);
category_scene!(settings_remote_net, RemoteNetwork, true);
category_scene!(settings_system, SystemUpdates, false);

fn settings_column() -> App {
    let mut app = stress_app();
    app.open_tab(Destination::Settings.index());
    app.settle(0.4);
    app.press(Key::Back);
    app.settle(0.3);
    app
}

fn details() -> App {
    on_scene("details_show_30_seasons")
}
fn sources() -> App {
    on_scene("sources_form_jellyfin")
}

fn sources_pick() -> App {
    tv_providers::lan::isolate(true);
    let mut app = on_scene("sources_add");
    tv_wait::until("the source search to finish", || {
        app.step(1.0 / 60.0);
        app.sources_editor()
            .is_some_and(|e| !e.is_detecting() && !e.searches().is_empty())
    });
    app
}

fn sources_tuner() -> App {
    on_scene("sources_form_tuner")
}

fn sources_hdhomerun() -> App {
    on_scene("sources_form_hdhomerun")
}

fn scan_from_add() -> App {
    let app = on_scene("sources_scan");
    assert!(app.panel_open(), "the Add form scan opens the scan screen");
    app
}

fn search_satellite() -> App {
    use tv_core::registry::{ProviderEntry, Registry};
    use tv_providers::iptv::Iptv;
    let mut list = String::from("#EXTM3U\n");
    for i in 0..40 {
        list.push_str(&format!(
            "#EXTINF:-1 tvg-id=\"{i}\" tvg-chno=\"{i}\" group-title=\"tv\",BBC One Wales {i} HD\nhttp://box:8875/?freq=10847&pids={i}\n"
        ));
    }
    let path = std::env::temp_dir().join(format!("tvb-state-sat-{}.m3u", std::process::id()));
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
    app.open_tab(Destination::Search.index());
    app.type_text("bbc");
    app.wait_loaded();
    assert_eq!(app.search_results().len(), 40);
    app
}

fn metadata_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-state-meta-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn share() -> App {
    let mut app = stress_app();
    app.open_share(tv_app::view_share::Discovery::Known(Vec::new()));
    tv_wait::until("the share page to listen", || {
        app.step(1.0 / 60.0);
        app.share_address().is_some()
    });
    app
}

fn playback_options() -> App {
    let options = (0..9)
        .map(|i| lumina_video_core::playback_plan::PlanOption {
            stage: ["decoder", "audio route", "audio passthrough"][i % 3].into(),
            name: format!(
                "Dolby Digital Plus, 6 channels, passthrough via the TV media pipeline {i}"
            ),
            state: [
                lumina_video_core::playback_plan::OptionState::Chosen,
                lumina_video_core::playback_plan::OptionState::Alternative,
                lumina_video_core::playback_plan::OptionState::Refused,
            ][i / 3],
            reason: "the platform pipeline takes only: opus, pcm_s16le, ac3, eac3".into(),
            cost: None,
        })
        .collect::<Vec<_>>();
    let mut app = stress_app();
    app.use_planner(Arc::new(move |_| Ok(options.clone())));
    let item = tv_core::media::MediaItem::new(
        tv_core::media::MediaId::new("demo", "s-long"),
        tv_core::media::MediaKind::Movie,
        "Evening Orchestra (2023)",
    );
    app.open_playback_options(item);
    tv_wait::until("the playback options to load", || {
        app.step(1.0 / 60.0);
        !app.panel_busy()
    });
    app.settle(0.5);
    assert!(app.panel_open());
    assert_eq!(app.panel_rows().len(), 9, "{:?}", app.panel_rows());
    app
}

fn metadata() -> App {
    tv_app::config::override_config_dir_on_this_thread(Some(metadata_dir()));
    let mut app = stress_app();
    app.open_tab(Destination::Settings.index());
    app.wait_loaded();
    app.open_metadata();
    app.settle(0.5);
    assert!(app.panel_open());
    app
}

fn fixmatch() -> App {
    struct Three;
    impl tv_core::metadata::MetadataService for Three {
        fn id(&self) -> &'static str {
            tv_core::metadata::TMDB
        }
        fn name(&self) -> &'static str {
            "TMDB"
        }
        fn attribution(&self) -> &'static str {
            tv_core::metadata::TMDB_NOTICE
        }
        fn search(
            &self,
            k: tv_core::metadata::SearchKind,
            _: &str,
            _: Option<u16>,
        ) -> tv_core::metadata::MetadataResult<Vec<tv_core::metadata::Candidate>> {
            let row = |id: &str, t: &str, y: u16, o: &str| tv_core::metadata::Candidate {
                service: tv_core::metadata::TMDB.into(),
                id: id.into(),
                kind: k,
                title: t.into(),
                year: Some(y),
                overview: Some(o.into()),
                poster_url: None,
            };
            Ok(vec![
                row("1", "Evening Orchestra", 2023, "A conductor returns home."),
                row("2", "Evening Orchestra Live", 2023, "The concert film."),
                row(
                    "3",
                    "The Evening Orchestra",
                    1961,
                    "An older drama about a village band.",
                ),
            ])
        }
        fn fetch(
            &self,
            _: tv_core::metadata::SearchKind,
            _: &str,
        ) -> tv_core::metadata::MetadataResult<tv_core::metadata::Metadata> {
            Err(tv_core::metadata::MetadataError::NotFound)
        }
        fn episode(
            &self,
            _: &str,
            _: u32,
            _: u32,
        ) -> tv_core::metadata::MetadataResult<tv_core::metadata::EpisodeMeta> {
            Err(tv_core::metadata::MetadataError::NotFound)
        }
        fn image(
            &self,
            _: &str,
            _: tv_core::media::ImageKind,
        ) -> tv_core::metadata::MetadataResult<Vec<u8>> {
            Ok(Vec::new())
        }
        fn test(&self) -> tv_core::metadata::MetadataResult<String> {
            Ok(String::new())
        }
    }
    let dir = std::env::temp_dir().join(format!("tvb-state-fix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = tv_store::ConfigStore::open(&dir).unwrap();
    let library = tv_store::LibraryStore::open(&dir).unwrap();
    tv_core::metadata::enricher::set_mode(&config, "demo", tv_core::metadata::Mode::Tmdb).unwrap();
    let enricher = tv_core::metadata::enricher::Enricher::new(
        config,
        library,
        Arc::new(|_| Some(Arc::new(Three) as Arc<dyn tv_core::metadata::MetadataService>)),
        tv_core::metadata::enricher::system_clock(),
    );
    let mut app = stress_app();
    app.wait_loaded();
    let item = tv_core::media::MediaItem::new(
        tv_core::media::MediaId::new("demo", "x"),
        tv_core::media::MediaKind::Movie,
        "Evening Orchestra (2023)",
    );
    app.open_fix_match_with(item, enricher);
    tv_wait::until("the matches to load", || {
        app.step(1.0 / 60.0);
        !app.panel_busy()
    });
    app.settle(0.5);
    assert!(app.panel_open());
    assert!(app.panel_rows().len() >= 5, "{:?}", app.panel_rows());
    app
}

#[cfg(feature = "os")]
fn network() -> App {
    let mut app = stress_app();
    app.open_tab(Destination::Settings.index());
    app.wait_loaded();
    app.open_network();
    app.settle(0.5);
    assert!(app.network().is_some());
    app
}

fn setup() -> App {
    use tv_app::setup_boot;
    use tv_core::setup::fakes::{
        FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs,
    };
    let dir = std::env::temp_dir().join(format!("tvb-state-setup-{}", std::process::id()));
    let jelly = FakeBackend::new().with_found(vec![
        fake_found(
            "Living room server with a rather long name indeed",
            "http://192.168.1.20:8096",
        ),
        fake_found("Garage", "http://192.168.1.31:8096"),
        fake_found("Attic", "http://192.168.1.32:8096"),
    ]);
    let conns = fake_connectors(
        Arc::new(jelly),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = setup_boot::runner(Arc::new(FakeNetwork::wired()), conns.clone(), dir.clone());
    let factory = setup_boot::factory(fake_specs(), conns, dir);
    let mut app = App::new();
    app.begin_setup(runner, factory);
    tv_wait::until("three detected sources", || {
        app.step(1.0 / 60.0);
        app.setup_editor().is_some_and(|e| e.detected().len() >= 3)
    });
    app
}

fn channels() -> App {
    use tv_app::data::LiveEntry;
    use tv_core::media::{MediaId, MediaItem, MediaKind};
    let entries = (0..12)
        .map(|i| LiveEntry {
            item: MediaItem::new(
                MediaId::new("sat", i.to_string()),
                MediaKind::Channel,
                format!("BBC One Wales {i} HD"),
            ),
            number: Some(i.to_string()),
            guide: Vec::new(),
            tuned_to: Some("10847 MHz H 23000".into()),
            radio: false,
            offset_minutes: None,
            lcn: None,
            bouquets: Vec::new(),
            hd: false,
        })
        .collect();
    let mut app = App::new();
    app.wait_loaded();
    app.open_channels_with(entries, 1_700_000_000);
    app
}

fn live() -> App {
    use tv_app::data::LiveEntry;
    use tv_core::media::{MediaId, MediaItem, MediaKind, Programme};
    let now = tv_app::view_details::now_secs();
    let entries = (0..40)
        .map(|i| {
            let id = MediaId::new("sat", i.to_string());
            let mut item = MediaItem::new(
                id.clone(),
                MediaKind::Channel,
                format!("BBC One Wales {i} HD"),
            );
            item.favourite = i % 7 == 0;
            if i % 5 == 3 {
                item.overview = Some("Encrypted, needs a card".into());
            }
            let guide = if i % 9 == 8 {
                Vec::new()
            } else {
                let mut start = now - 3600 - (i as i64 % 4) * 600;
                (0..12)
                    .map(|k| {
                        let len = 900 + (k as i64 * 37 + i as i64 * 11) % 5 * 900;
                        let mut p = Programme::new(
                            id.clone(),
                            format!("Programme {i} {k}"),
                            start,
                            start + len,
                        );
                        start += len;
                        p.description = "A long description of what is on, written to fill the detail strip with more than one line of text so the layout is checked.".into();
                        p.genre = "Drama".into();
                        p.rating = "12+".into();
                        p
                    })
                    .collect()
            };
            LiveEntry {
                item,
                number: Some((100 + i).to_string()),
                guide,
                tuned_to: Some("10847 MHz H 23000".into()),
                radio: i % 11 == 10,
                offset_minutes: None,
                lcn: None,
                bouquets: Vec::new(),
                hd: false,
            }
        })
        .collect();
    let mut app = App::new();
    app.wait_loaded();
    app.open_channels_with(entries, now);
    app
}

fn live_scrolled(rows: f32) -> App {
    let mut app = live();
    app.live_view_mut().unwrap().hold_scroll_rows(rows);
    app
}

fn live_half_row_under_the_header() -> App {
    live_scrolled(0.5)
}

fn live_one_and_a_third_rows_under_the_header() -> App {
    live_scrolled(1.35)
}

fn tuner() -> App {
    use tv_core::media::{FrontendRow, SignalReading};
    let rows = (0..3)
        .map(|i| FrontendRow {
            index: i,
            name: "TurboSight TBS 6522".into(),
            kind: "DVB-S2".into(),
            in_use: i == 0,
            freq_mhz: 10847,
            reading: SignalReading {
                locked: true,
                strength: 80,
                quality: 66,
            },
        })
        .collect();
    let mut app = App::new();
    app.wait_loaded();
    app.open_tuner_with(vec![("Dish".into(), rows)]);
    app
}

fn scan() -> App {
    use tv_app::view_scan::ScanJob;
    use tv_providers::tuner::mpegts::Polarisation;
    use tv_providers::tuner::scan::Collect;
    use tv_providers::tuner::{FrontendCaps, System, TsStream, Tune, TunerBackend, TunerError};

    struct Idle;
    impl TunerBackend for Idle {
        fn kind(&self) -> &'static str {
            "idle"
        }
        fn describe(&self) -> Result<FrontendCaps, TunerError> {
            Ok(FrontendCaps {
                systems: vec![(System::DvbS2, 1)],
            })
        }
        fn open(&self, _: &Tune, _: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
            Err(TunerError::Busy)
        }
        fn stream_url(&self, _: &Tune, _: &[u16]) -> String {
            "http://127.0.0.1:1/".into()
        }
    }

    let mut app = App::new();
    app.wait_loaded();
    app.open_scan_with(ScanJob {
        id: "sat".into(),
        plan: "plan".into(),
        backend: Arc::new(Idle),
        table: vec![Tune::satellite(
            10_714_000,
            Polarisation::Horizontal,
            22_000,
            false,
        )],
        timing: Collect::default(),
    });
    app
}

fn entries() -> Vec<Entry> {
    let e = |name, clipped, scroll, build| Entry {
        name,
        clipped,
        scroll,
        focusable: name != "scan" && name != "scan_from_add",
        build,
    };
    let rows = Scroll::Rows("rows slide sideways to keep the focused card in view");
    let list = Scroll::Vertical("the list scrolls vertically to keep focus in view");
    let grid = Scroll::Vertical("the poster grid scrolls vertically to keep focus in view");
    let category =
        Scroll::Vertical("the rows of a category scroll vertically to keep focus in view");
    let vertical_column =
        Scroll::Vertical("the category column is a fixed list that fits, the pane scrolls");
    vec![
        e("home", true, rows, home),
        e("movies", true, grid, movies),
        e("shows", true, grid, shows),
        e("library", true, grid, library),
        e("search", true, grid, search),
        e("settings", false, list, settings),
        e("settings_column", false, vertical_column, settings_column),
        e("settings_sources", false, category, settings_sources),
        e("settings_picture", false, category, settings_picture),
        e("settings_sound", false, category, settings_sound),
        e("settings_subtitles_cat", false, category, settings_subs),
        e("settings_accessibility", false, category, settings_access),
        e(
            "settings_remote_network",
            false,
            category,
            settings_remote_net,
        ),
        e("settings_system", false, category, settings_system),
        e("details", true, rows, details),
        e("sources", false, Scroll::Never, sources),
        e("sources_pick", false, Scroll::Never, sources_pick),
        e("sources_tuner", false, Scroll::Never, sources_tuner),
        e("sources_hdhomerun", false, Scroll::Never, sources_hdhomerun),
        e("scan_from_add", false, Scroll::Never, scan_from_add),
        e("setup", false, Scroll::Never, setup),
        e("search_satellite", true, grid, search_satellite),
        e("settings_subtitles", false, list, settings_subtitles),
        e("settings_updates", false, list, settings_updates),
        e("network", false, Scroll::Never, network),
        e("metadata", false, Scroll::Never, metadata),
        e("fixmatch", false, Scroll::Never, fixmatch),
        e("playback_options", false, Scroll::Never, playback_options),
        e("share", false, Scroll::Never, share),
        e("channels", false, list, channels),
        e("live", false, list, live),
        e("live_half_row", false, list, live_half_row_under_the_header),
        e(
            "live_scrolled",
            false,
            list,
            live_one_and_a_third_rows_under_the_header,
        ),
        e("tuner", false, Scroll::Never, tuner),
        e("scan", false, Scroll::Never, scan),
    ]
}

#[cfg(not(feature = "os"))]
fn network() -> App {
    unreachable!("the network screen is compiled out without the os feature")
}

fn os_only(name: &str) -> bool {
    matches!(name, "network")
}

fn run(names: &[&str]) {
    run_on(names, &layout_shapes());
}

fn layout_shapes() -> Vec<(f32, f32)> {
    let mut seen: Vec<(i32, i32)> = Vec::new();
    let mut out = Vec::new();
    for (w, h) in SHAPES {
        let l = tv_app::layout::Layout::new(w, h, 0);
        let key = (l.w.round() as i32, (l.h / 50.0).round() as i32);
        if !seen.contains(&key) {
            seen.push(key);
            out.push((w, h));
        }
    }
    out
}

fn home_rails_top(w: f32, h: f32) -> f32 {
    let lay = tv_app::layout::Layout::new(w, h, 0);
    (lay.rows_base() - tv_app::view_home::RAIL_HEAD) * lay.scale
}

fn run_on(names: &[&str], shapes: &[(f32, f32)]) {
    run_in(&mut stage(), names, shapes);
}

struct HeldLogos(Arc<std::sync::RwLock<()>>);

impl tv_app::images::Fetcher for HeldLogos {
    fn fetch(&self, _: &tv_app::images::ImageSource) -> Result<Vec<u8>, String> {
        drop(self.0.read());
        Err("held".into())
    }
}

#[test]
fn search_placeholder_letters_stay_under_the_top_nav() {
    let gate = Arc::new(std::sync::RwLock::new(()));
    let held = gate.write().unwrap();
    let dir = std::env::temp_dir().join(format!("tvb-state-held-{}", std::process::id()));
    let mut st = Stage::with_fetcher(
        Arc::new(Gpu::headless().unwrap()),
        Arc::new(HeldLogos(gate.clone())),
        tv_app::images::DiskCache::new(dir.clone(), 1 << 20),
    )
    .unwrap();
    run_in(
        &mut st,
        &["search_satellite"],
        &[(1080.0, 1920.0), (390.0, 844.0)],
    );
    drop(held);
    let _ = std::fs::remove_dir_all(dir);
}

fn run_in(st: &mut Stage, names: &[&str], shapes: &[(f32, f32)]) {
    let all = entries();
    let mut checked = 0;
    let mut failures: Vec<String> = Vec::new();
    for name in names {
        if os_only(name) && cfg!(not(feature = "os")) {
            continue;
        }
        let entry = all.iter().find(|e| e.name == *name).unwrap();
        let mut screen_samples = 0;
        let mut screen_cells = 0;
        for &(w, h) in shapes {
            let mut app = (entry.build)();
            let rows_from = match entry.name {
                "home" => home_rails_top(w, h),
                _ if entry.clipped => h * 0.4,
                _ => h,
            };
            let (t, found) = check_states(entry.name, &mut app, st, w, h, rows_from, entry.scroll);
            failures.extend(found);
            screen_samples += t.samples;
            screen_cells += t.cells;
        }
        assert!(
            screen_cells > 0 || !entry.focusable,
            "{name} reported no focus cells at any size, so nothing was checked"
        );
        assert!(screen_samples > 0, "{name} sampled nothing");
        checked += 1;
    }
    assert_eq!(
        checked,
        names
            .iter()
            .filter(|n| !(os_only(n) && cfg!(not(feature = "os"))))
            .count()
    );
    failures.dedup();
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn home_and_library_screens_keep_text_apart_in_every_state() {
    run(&["home", "movies", "shows", "library"]);
}

#[test]
fn search_keeps_text_apart_in_every_state() {
    run(&["search", "search_satellite"]);
}

#[test]
fn settings_screens_keep_text_apart_in_every_state() {
    run(&["settings", "settings_subtitles", "settings_updates"]);
}

#[test]
fn network_screens_keep_text_apart_in_every_state() {
    run(&["network"]);
}

#[test]
fn metadata_screens_keep_text_apart_in_every_state() {
    run(&["metadata"]);
}

#[test]
fn match_and_playback_option_screens_keep_text_apart_in_every_state() {
    run(&["fixmatch", "playback_options", "share"]);
}

#[test]
fn settings_column_and_sources_keep_text_apart_in_every_state() {
    run(&["settings_column", "settings_sources"]);
}

#[test]
fn settings_picture_keeps_text_apart_in_every_state() {
    run(&["settings_picture"]);
}

#[test]
fn settings_middle_categories_keep_text_apart_in_every_state() {
    run_on(
        &["settings_sound", "settings_subtitles_cat"],
        &layout_shapes(),
    );
}

#[test]
fn settings_last_categories_keep_text_apart_in_every_state() {
    run_on(
        &[
            "settings_accessibility",
            "settings_remote_network",
            "settings_system",
        ],
        &layout_shapes(),
    );
}

#[test]
fn the_layout_shapes_cover_every_distinct_settings_layout() {
    let shapes = layout_shapes();
    assert!(shapes.len() < SHAPES.len());
    for (w, h) in SHAPES {
        let l = tv_app::layout::Layout::new(w, h, 0);
        assert!(
            shapes.iter().any(|&(sw, sh)| {
                let s = tv_app::layout::Layout::new(sw, sh, 0);
                (s.w - l.w).abs() < 2.0 && (s.h - l.h).abs() < 50.0 && s.stacked() == l.stacked()
            }),
            "{w}x{h} has no shape with its layout"
        );
    }
}

#[test]
fn every_settings_category_has_a_state_check() {
    use tv_app::settings_registry::{CategoryId, REGISTRY};
    let all = entries();
    let names = [
        (CategoryId::Sources, "settings_sources"),
        (CategoryId::Picture, "settings_picture"),
        (CategoryId::Sound, "settings_sound"),
        (CategoryId::Subtitles, "settings_subtitles_cat"),
        (CategoryId::Accessibility, "settings_accessibility"),
        (CategoryId::RemoteNetwork, "settings_remote_network"),
        (CategoryId::SystemUpdates, "settings_system"),
    ];
    for c in &REGISTRY {
        let (_, name) = names
            .iter()
            .find(|(id, _)| *id == c.id)
            .unwrap_or_else(|| panic!("{:?} has no state check scene", c.id));
        assert!(all.iter().any(|e| e.name == *name), "{name} missing");
    }
}

#[test]
fn pushed_screens_keep_text_apart_in_every_state() {
    run(&["details", "sources", "setup"]);
}

#[test]
fn the_layout_group_runs_with_lan_isolation_on() {
    assert!(
        std::env::var_os(tv_providers::lan::ISOLATE_VAR).is_some_and(|v| v != "0"),
        "run through scripts/test-env.sh (cargo nextest) so no layout test reaches the real network"
    );
}

#[test]
fn the_add_source_screens_keep_text_apart_in_every_state() {
    run(&["sources_pick", "sources_tuner"]);
    assert_eq!(
        tv_providers::lan::sockets_opened(),
        0,
        "a layout test opened a real network socket"
    );
}

#[test]
fn the_device_add_screens_keep_text_apart_in_every_state() {
    run(&["sources_hdhomerun", "scan_from_add"]);
    assert_eq!(
        tv_providers::lan::sockets_opened(),
        0,
        "a layout test opened a real network socket"
    );
}

#[test]
fn text_that_stays_inside_the_clip_never_disappears_while_a_list_scrolls() {
    let mut st = stage();
    let table: [(&str, f32); 5] = [
        ("library", 250.0),
        ("movies", 250.0),
        ("shows", 250.0),
        ("search_results", 150.0),
        ("settings", 242.0),
    ];
    let (w, h) = (1920.0, 1080.0);
    let mut failures = Vec::new();
    for (name, clip_top) in table {
        let mut app = on_scene(name);
        app.settle(0.5);
        for _ in 0..3 {
            frame(&mut app, &mut st, w, h);
        }
        app.input(Event::PointerMoved(Point {
            x: w * 0.5,
            y: h * 0.7,
        }));
        let mut steps = 0;
        let mut before = frame(&mut app, &mut st, w, h);
        for _ in 0..60 {
            app.input(Event::Wheel {
                dx: 0.0,
                dy: -0.08,
                lines: true,
                mods: glass_bench_core::input::Mods::default(),
            });
            for _ in 0..3 {
                frame(&mut app, &mut st, w, h);
            }
            let after = frame(&mut app, &mut st, w, h);
            let unique = |v: &[TextBox], t: &str| v.iter().filter(|b| b.0 == t).count() == 1;
            let find = |v: &[TextBox], t: &str| v.iter().find(|b| b.0 == t).cloned();
            let mut shifts: Vec<f32> = before
                .iter()
                .filter(|b| unique(&before, &b.0) && unique(&after, &b.0))
                .filter_map(|b| find(&after, &b.0).map(|a| a.2 - b.2))
                .collect();
            shifts.sort_by(|a, b| a.partial_cmp(b).unwrap());
            if shifts.len() >= 3 {
                let shift = shifts[shifts.len() / 2];
                if shift.abs() > 1.0 {
                    steps += 1;
                }
                for b in before
                    .iter()
                    .filter(|b| unique(&before, &b.0) && b.2 >= clip_top && b.0.chars().count() > 1)
                {
                    let y = b.2 + shift;
                    if find(&after, &b.0).is_none()
                        && y > clip_top + 2.0
                        && y + b.4 < h - 2.0
                        && b.3 > 4.0
                    {
                        failures.push(format!(
                            "{name}: {:?} vanished at y {y} after a scroll step of {shift}",
                            b.0
                        ));
                    }
                }
            }
            before = after;
        }
        println!("{name}: {steps} scroll steps checked");
        if steps == 0 {
            println!("{name}: content fits, no scroll");
        } else {
            assert!(steps > 3, "{name} scrolled only {steps} steps");
        }
    }
    failures.dedup();
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn a_live_list_scrolled_half_a_row_still_shows_the_name_and_number_of_the_top_row() {
    let mut st = stage();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        for rows in [0.5, 1.35] {
            let mut app = live_scrolled(rows);
            st.begin_frame(1.0 / 60.0);
            let p = app.paint(&mut st, w, h);
            let runs = p.text_runs();
            let first = rows.floor() as usize;
            for want in [
                format!("BBC One Wales {first} HD"),
                (100 + first).to_string(),
            ] {
                assert!(
                    runs.contains(&want),
                    "{w}x{h} scrolled {rows} rows: top row text {want:?} missing"
                );
            }
            if rows == 0.5 {
                write_still(&mut st, &mut app, w, h, "live_half_row");
            }
        }
    }
}

#[test]
fn live_and_tuner_screens_keep_text_apart_in_every_state() {
    run(&[
        "channels",
        "live",
        "live_half_row",
        "live_scrolled",
        "tuner",
        "scan",
    ]);
}

fn scan_phase_view(
    phase: tv_providers::tuner::progress::Phase,
) -> tv_providers::tuner::connector::ScanView {
    use tv_providers::tuner::book::Kind;
    use tv_providers::tuner::mpegts::Polarisation;
    use tv_providers::tuner::progress::{Board, FoundService, Phase};
    use tv_providers::tuner::{Reading, Tune};
    let tune = |mhz: u32| Tune::satellite(mhz * 1000, Polarisation::Vertical, 23_000, true);
    let mut b = Board::new(0, 2500);
    let mut lines = Vec::new();
    let rows = if matches!(phase, Phase::Starting | Phase::Waiting) {
        0
    } else {
        3
    };
    for i in 0..rows {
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
            (0..4)
                .map(|k| FoundService {
                    key: format!("{mhz}:{k}"),
                    name: format!("Channel {mhz} {k} HD"),
                    number: 0,
                    kind: if k == 3 { Kind::Radio } else { Kind::Tv },
                    encrypted: k == 1,
                    hd: k == 0,
                    freq_khz: mhz * 1000,
                    service_id: 100 + k,
                    pids: vec![0, 256, 257],
                })
                .collect(),
        );
        b.finish(false, 4, None, i as u64 * 4000 + 3500);
        lines.push((mhz * 1000, "4 new services, quality 64%".to_string()));
    }
    match phase {
        Phase::Tuning | Phase::Stopping => {
            b.begin(&tune(10_847), 12_000);
            b.signal(
                Some(Reading {
                    locked: false,
                    strength: 42,
                    quality: 18,
                }),
                12_400,
            );
        }
        Phase::Between => b.next = Some((10_862_000, Some(Polarisation::Vertical))),
        _ => {}
    }
    b.phase = phase;
    let done = lines.len() as u32;
    tv_providers::tuner::connector::ScanView {
        generation: 1,
        running: phase.live(),
        phase,
        done,
        total: if phase == Phase::Finished { done } else { 12 },
        found: b.found.len() as u32,
        label: String::new(),
        lines: Arc::new(lines),
        error: (phase == Phase::Failed).then(|| "Cannot reach the tuner".to_string()),
        error_detail: (phase == Phase::Failed)
            .then(|| "connect to 10.0.0.2:554: connection refused".to_string()),
        board: b,
        rev: 1,
        now_ms: 14_000,
    }
}

#[test]
fn the_scan_screen_fits_and_names_every_phase_at_five_sizes() {
    use tv_providers::tuner::progress::Phase;
    let phases = [
        (Phase::Idle, "Ready to tune"),
        (Phase::Starting, "Starting"),
        (Phase::Waiting, "Waiting for the tuner"),
        (Phase::Tuning, "Tuning 10847 MHz V"),
        (Phase::Between, "Finished 10847 MHz V"),
        (Phase::Stopping, "Stopping"),
        (Phase::Finished, "Finished"),
        (Phase::Stopped, "Stopped"),
        (Phase::Failed, "Scan failed"),
    ];
    let mut st = stage();
    let mut failures = Vec::new();
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
        (412.0, 900.0),
    ] {
        for (phase, word) in phases {
            let mut app = App::new();
            app.open_scan_showing(scan_phase_view(phase));
            let boxes = frame(&mut app, &mut st, w, h);
            if !boxes.iter().any(|b| b.0.starts_with(word)) {
                failures.push(format!(
                    "{phase:?} {w}x{h}: no {word:?} in {:?}",
                    boxes.iter().map(|b| &b.0).collect::<Vec<_>>()
                ));
            }
            if boxes.iter().any(|b| b.0 == "Not tuning") {
                failures.push(format!("{phase:?} {w}x{h}: says Not tuning"));
            }
            if phase == Phase::Between && !boxes.iter().any(|b| b.0 == "Next 10862 MHz V") {
                failures.push(format!("Between {w}x{h}: no next transponder"));
            }
            for v in tv_app::scenes::violations(&boxes, w, h, 0.0) {
                failures.push(format!("{phase:?} {w}x{h}: {v}"));
            }
            if (w, h) == (1280.0, 720.0) || (w, h) == (390.0, 844.0) {
                write_still(
                    &mut st,
                    &mut app,
                    w,
                    h,
                    &format!("scan_{phase:?}").to_lowercase(),
                );
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn write_still(st: &mut Stage, app: &mut App, w: f32, h: f32, name: &str) {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    for _ in 0..30 {
        frame(app, st, w, h);
    }
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let path = std::path::Path::new(&dir).join(format!("{name}_{w}x{h}.png"));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}

#[test]
fn the_metadata_and_fix_match_panels_are_checked_with_the_back_pill() {
    for build in [metadata as fn() -> App, fixmatch] {
        let app = build();
        assert!(app.pushed_view_open());
        assert!(app.panel_open());
    }
    let entries = entries();
    for name in ["metadata", "fixmatch"] {
        assert!(entries.iter().any(|e| e.name == name), "{name}");
    }
    let mut st = stage();
    for (w, h) in SHAPES {
        for build in [metadata as fn() -> App, fixmatch] {
            let mut app = build();
            app.input(glass_bench_core::input::Event::PointerMoved(
                glass_bench_core::input::Point { x: 300.0, y: 300.0 },
            ));
            let boxes = frame(&mut app, &mut st, w, h);
            assert!(
                boxes.iter().any(|b| b.0 == "Back"),
                "no pill box at {w}x{h}"
            );
        }
    }
}

#[test]
fn the_power_notices_fit_the_screen_at_every_size() {
    let mut st = stage();
    for text in [tv_core::power::WEAK_SUPPLY, tv_core::power::POWER_DROP] {
        let mut app = home();
        for (w, h) in SHAPES {
            app.show_toast(text);
            for _ in 0..8 {
                frame(&mut app, &mut st, w, h);
            }
            let boxes = frame(&mut app, &mut st, w, h);
            let said: Vec<_> = boxes
                .iter()
                .filter(|b| !b.0.is_empty() && text.contains(b.0.as_str()))
                .filter(|b| b.0.len() > 20)
                .collect();
            assert!(!said.is_empty(), "no notice at {w}x{h}: {boxes:?}");
            for b in said {
                assert!(
                    b.1 >= 0.0 && b.2 >= 0.0 && b.1 + b.3 <= w && b.2 + b.4 <= h,
                    "notice off screen at {w}x{h}: {b:?}"
                );
            }
            write_still(&mut st, &mut app, w, h, &format!("power_{}", text.len()));
        }
    }
}

#[test]
fn the_tmdb_logo_sits_beside_the_tmdb_notice_at_every_size() {
    let mut st = stage();
    let logo = st.tmdb_logo().expect("logo decodes");
    let ratio = logo.size.0 as f32 / logo.size.1 as f32;
    assert!(
        (ratio - 273.42 / 35.52).abs() < 0.1,
        "stretched artwork {ratio}"
    );
    for (w, h) in SHAPES {
        let mut app = metadata();
        frame(&mut app, &mut st, w, h);
        let key = app
            .panel_rows()
            .iter()
            .position(|r| r.title == "TMDB read access token")
            .unwrap();
        for _ in 0..key {
            app.press(Key::Down);
        }
        app.settle(0.5);
        for _ in 0..3 {
            frame(&mut app, &mut st, w, h);
        }
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(&mut st, w, h);
        let drawn: Vec<_> = p
            .image_ops()
            .into_iter()
            .filter(|i| i.tex == logo.tex)
            .collect();
        assert_eq!(drawn.len(), 1, "{w}x{h}");
        let r = drawn[0].rect;
        assert!(
            r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= w && r.y + r.h <= h,
            "logo off screen at {w}x{h}: {r:?}"
        );
        assert!((r.w / r.h - ratio).abs() < 0.2, "{w}x{h}: {r:?}");
        let boxes = p.text_boxes();
        let title = boxes.iter().find(|b| b.0 == "Metadata").unwrap();
        assert!(r.h < title.4, "logo outranks the title at {w}x{h}: {r:?}");
        assert!(r.h < h * 200.0 / 1080.0, "{w}x{h}");
        let notice = boxes
            .iter()
            .find(|b| b.0.starts_with("This product uses"))
            .unwrap_or_else(|| panic!("no notice at {w}x{h}: {boxes:?}"));
        let mid = r.y + r.h * 0.5;
        assert!(
            (mid - (notice.2 + notice.4 * 0.5)).abs() < notice.4 * 3.0,
            "logo away from the notice at {w}x{h}: {r:?} {notice:?}"
        );
        let apart = notice.1 + notice.3 <= r.x + 0.5
            || notice.2 + notice.4 <= r.y + 0.5
            || r.y + r.h <= notice.2 + 0.5;
        assert!(apart, "logo over the notice at {w}x{h}: {r:?} {notice:?}");
    }
}

#[test]
fn metadata_screens_write_stills() {
    let mut st = stage();
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
        (412.0, 900.0),
    ] {
        let mut app = metadata();
        app.press(Key::Down);
        write_still(&mut st, &mut app, w, h, "metadata");
        let mut app = fixmatch();
        write_still(&mut st, &mut app, w, h, "fixmatch");
        let mut app = playback_options();
        write_still(&mut st, &mut app, w, h, "playback_options");
        let mut app = share();
        write_still(&mut st, &mut app, w, h, "share");
        let mut app = tuner();
        app.press(Key::Down);
        write_still(&mut st, &mut app, w, h, "tuner");
        let mut app = stress_app();
        app.wait_loaded();
        let mut item = tv_core::media::MediaItem::new(
            tv_core::media::MediaId::new("demo", "x"),
            tv_core::media::MediaKind::Movie,
            "Evening Orchestra",
        );
        item.overview = Some("A conductor returns home.".into());
        item.metadata_from = Some("TMDB".into());
        app.open_details_item(item);
        app.settle(0.6);
        write_still(&mut st, &mut app, w, h, "details_from");
    }
}

fn second_card(app: &App) -> (usize, usize) {
    let cells = app.focus_cells();
    *cells
        .iter()
        .find(|c| c.0 >= 2 && c.1 == 1)
        .unwrap_or_else(|| panic!("no second card in {cells:?}"))
}

#[test]
fn focused_and_hovered_cards_write_stills() {
    let mut st = stage();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut app = search_satellite();
        for _ in 0..4 {
            app.press(Key::Down);
        }
        for _ in 0..3 {
            app.press(Key::Right);
        }
        app.settle(0.6);
        write_still(&mut st, &mut app, w, h, "search_focused");
        let mut app = search_satellite();
        frame(&mut app, &mut st, w, h);
        let at = app.phone_search().map_or_else(
            || app.slot_center(4, 3).unwrap(),
            |s| {
                let r = s.phone_card(3).unwrap();
                let k = app.env.screen.density / app.env.layout.scale;
                Point {
                    x: (r.x + r.w * 0.5) * k * app.env.layout.scale,
                    y: (r.y + r.h * 0.5) * k * app.env.layout.scale,
                }
            },
        );
        app.input(Event::PointerMoved(Point {
            x: at.x + 0.5,
            y: at.y,
        }));
        app.input(Event::PointerMoved(at));
        app.settle(0.6);
        write_still(&mut st, &mut app, w, h, "search_hovered");
        let mut app = home();
        app.press(Key::Down);
        app.press(Key::Right);
        app.settle(0.6);
        write_still(&mut st, &mut app, w, h, "home_focused");
        let mut app = home();
        app.press(Key::Down);
        frame(&mut app, &mut st, w, h);
        let (row, col) = second_card(&app);
        let at = app.slot_center(row, col).unwrap();
        app.input(Event::PointerMoved(Point {
            x: at.x + 0.5,
            y: at.y,
        }));
        app.input(Event::PointerMoved(at));
        app.settle(0.6);
        write_still(&mut st, &mut app, w, h, "home_hovered");
    }
}

#[test]
fn hover_and_focus_write_stills_on_live_library_and_settings() {
    let mut st = stage();
    type Build = fn() -> App;
    let builds: [(&str, Build); 3] = [("live", live), ("library", library), ("settings", settings)];
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        for (name, build) in builds {
            let mut app = build();
            for _ in 0..3 {
                frame(&mut app, &mut st, w, h);
            }
            let cells = app.focus_cells();
            let (r, c) = cells[cells.len() / 2];
            let Some(at) = app.slot_center(r, c) else {
                continue;
            };
            app.input(Event::PointerMoved(Point {
                x: at.x + 0.5,
                y: at.y,
            }));
            app.input(Event::PointerMoved(at));
            app.settle(0.6);
            write_still(&mut st, &mut app, w, h, &format!("{name}_hover"));
            for down in [true, false] {
                app.input(Event::Key {
                    key: glass_bench_core::input::KeyName::Down,
                    down,
                    mods: glass_bench_core::input::Mods::default(),
                    repeat: false,
                });
            }
            app.settle(0.6);
            write_still(&mut st, &mut app, w, h, &format!("{name}_keyboard"));
        }
    }
}

#[test]
fn hover_and_focus_write_stills_on_search_home_and_details() {
    let mut st = stage();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        for name in ["search", "home", "details"] {
            let mut app = match name {
                "search" => search_satellite(),
                "home" => home(),
                _ => {
                    let mut a = home();
                    a.open_details(&tv_core::media::MediaId::new("demo", "show-1"));
                    a.settle(1.5);
                    a
                }
            };
            for _ in 0..3 {
                frame(&mut app, &mut st, w, h);
            }
            let cells = app.focus_cells();
            let (r, c) = match name {
                "search" if app.phone_search().is_some() => (1, 1),
                "search" => (4, 1),
                "home" => second_card(&app),
                _ => (0, 0),
            };
            assert!(cells.contains(&(r, c)), "{name}: {cells:?}");
            let Some(at) = app.slot_center(r, c) else {
                continue;
            };
            app.input(Event::PointerMoved(Point {
                x: at.x + 0.5,
                y: at.y,
            }));
            app.input(Event::PointerMoved(at));
            app.settle(0.6);
            write_still(&mut st, &mut app, w, h, &format!("{name}_hover"));
            for k in [
                glass_bench_core::input::KeyName::Right,
                glass_bench_core::input::KeyName::Left,
            ] {
                for down in [true, false] {
                    app.input(Event::Key {
                        key: k,
                        down,
                        mods: glass_bench_core::input::Mods::default(),
                        repeat: false,
                    });
                }
            }
            app.settle(0.6);
            write_still(&mut st, &mut app, w, h, &format!("{name}_keyboard"));
        }
    }
}

#[test]
fn hovering_a_button_after_the_season_rail_scrolled_brings_the_title_back() {
    let mut st = stage();
    for (w, h) in [(1280.0, 720.0), (600.0, 960.0)] {
        let mut app = details();
        frame(&mut app, &mut st, w, h);
        for _ in 0..3 {
            app.press(Key::Down);
        }
        for _ in 0..12 {
            app.press(Key::Right);
        }
        app.settle(0.6);
        write_still(&mut st, &mut app, w, h, "details_far_down");
        let at = app.slot_center(0, 0).unwrap();
        app.input(Event::PointerMoved(Point {
            x: at.x + 0.5,
            y: at.y,
        }));
        app.input(Event::PointerMoved(at));
        app.settle(0.6);
        let boxes = frame(&mut app, &mut st, w, h);
        let next = boxes.iter().find(|b| b.0 == "Next S30 E1").unwrap();
        assert!(next.2 >= 0.0, "{w}x{h}: Next S30 E1 at y {}", next.2);
        write_still(&mut st, &mut app, w, h, "details_hovered_back");
    }
}

#[test]
fn every_screen_in_the_registry_has_a_state_check() {
    let have = entries()
        .iter()
        .map(|e| e.name.to_string())
        .collect::<Vec<_>>();
    let mut want: Vec<String> = Destination::ALL
        .iter()
        .map(|d| d.name().to_string())
        .collect();
    for p in registry::pushed_views() {
        match p.as_str() {
            "DetailsView" => want.push("details".into()),
            "SetupView" => want.push("setup".into()),
            "SourceFlow" => want.push("sources".into()),
            _ => {}
        }
    }
    for name in ["channels", "tuner", "scan", "network"] {
        if !os_only(name) || cfg!(feature = "os") {
            want.push(name.into());
        }
    }
    registry::assert_present("screens", want, have);
}
