use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::live::GuideStatus;
use tv_app::overlay::{Focus, Menu};
use tv_app::stage::Stage;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, GuideCache, GuideEntry, Kind, Service};
use tv_providers::tuner::mpegts::PACKET;
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

const T0: i64 = 1_800_000_000;
const CAPTURE: &[u8] =
    include_bytes!("../../tv-providers/tests/fixtures/satip/astra_10847_v_tables.ts");

struct Feed {
    data: Vec<u8>,
    at: usize,
}

impl TsStream for Feed {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        if self.at >= self.data.len() {
            std::thread::sleep(wait.min(Duration::from_millis(5)));
            return Err(TunerError::Timeout);
        }
        let out = self.data[self.at..].to_vec();
        self.at = self.data.len();
        Ok(out)
    }
    fn signal(&self) -> Option<Reading> {
        None
    }
}

struct Air {
    feed: bool,
    gate: Arc<std::sync::atomic::AtomicBool>,
}

impl TunerBackend for Air {
    fn kind(&self) -> &'static str {
        "fake"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 2)],
        })
    }
    fn open(&self, _: &Tune, _: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        while !self.gate.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        if self.feed {
            Ok(Box::new(Feed {
                data: CAPTURE.to_vec(),
                at: 0,
            }))
        } else {
            Err(TunerError::Busy)
        }
    }
    fn stream_url(&self, _: &Tune, _: &[u16]) -> String {
        "http://127.0.0.1:1/".into()
    }
}

fn service(key: &str, name: &str, number: u32, sid: u16) -> Service {
    Service {
        key: key.into(),
        name: name.into(),
        number,
        kind: Kind::Tv,
        scrambled: false,
        service_id: sid,
        tune: Some(Tune::satellite(
            10_847_000,
            tv_providers::tuner::Polarisation::Horizontal,
            23_000,
            true,
        )),
        pids: vec![0, 17, 18],
        url: Some(format!("http://10.0.0.2:8875/?src=1&freq=10847&pids={sid}")),
        provider: String::new(),
        bouquets: Vec::new(),
        lcn: None,
        hd: false,
    }
}

fn entry(sid: u16, start: i64, end: i64, title: &str, text: &str) -> GuideEntry {
    GuideEntry {
        service_id: sid,
        start,
        end,
        title: title.into(),
        text: text.into(),
        genre: String::new(),
        rating: String::new(),
        crid_series: String::new(),
        crid_episode: String::new(),
        image_url: String::new(),
    }
}

fn captured_service_ids() -> Vec<(u16, i64, i64)> {
    let mut reader = tv_providers::tuner::mpegts::SectionReader::new();
    let mut b = tv_providers::tuner::guide::GuideBuilder::new(&["eng"]);
    for p in CAPTURE.chunks(PACKET) {
        for (_, s) in reader.push(p) {
            b.push_section(&s);
        }
    }
    b.finish()
        .into_iter()
        .map(|e| (e.service_id, e.start, e.end))
        .collect()
}

struct Rig {
    app: App,
    clock: Arc<AtomicI64>,
    st: Stage,
    gate: Arc<std::sync::atomic::AtomicBool>,
}

fn rig(name: &str, cached: bool, feed: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("tvb-prog-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir));
    let air = captured_service_ids();
    let air_sid = air.first().map(|a| a.0).unwrap_or(1);
    ChannelBook {
        services: vec![
            service("a", "BBC One NI HD", 1, 100),
            service("b", "Quiet Channel", 2, 101),
            service("c", "On Air", 3, air_sid),
        ],
        tot_offset_minutes: Some(0),
        ..ChannelBook::default()
    }
    .save(&book::path_for("sat"))
    .unwrap();
    let entries = if cached {
        vec![
            entry(
                100,
                T0,
                T0 + 3600,
                "Evening News",
                "The full description of the evening news, with the headlines and the weather.",
            ),
            entry(100, T0 + 3600, T0 + 7200, "Weather", "Rain later."),
            entry(100, T0 + 7200, T0 + 12600, "Late Film", ""),
        ]
    } else {
        Vec::new()
    };
    GuideCache {
        fetched_at: T0,
        entries,
    }
    .save(&book::guide_path_for("sat"))
    .unwrap();
    let mut r = Registry::new();
    let gate = Arc::new(std::sync::atomic::AtomicBool::new(true));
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
        Arc::new(
            Tuner::new(
                "sat",
                "Dish",
                Arc::new(Air {
                    feed,
                    gate: gate.clone(),
                }),
            )
            .with_paths(book::path_for("sat"), book::guide_path_for("sat"))
            .with_dwells(Duration::from_millis(300), Duration::from_millis(300)),
        ),
    );
    let mut app = App::with_data(Data::new(r));
    app.use_fake_player();
    app.wait_loaded();
    let clock = Arc::new(AtomicI64::new(T0 + 900));
    let c = clock.clone();
    app.set_epoch_clock(Box::new(move || c.load(Ordering::SeqCst)));
    let st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    Rig {
        app,
        clock,
        st,
        gate,
    }
}

impl Rig {
    fn tune(&mut self, row: usize) {
        self.app.open_channels();
        for _ in 0..400 {
            self.app.step(1.0 / 60.0);
            if self
                .app
                .live_view()
                .is_some_and(|v| !v.loading && v.model.count() >= 3)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.app.settle(0.3);
        for _ in 0..row {
            self.app.press(Key::Down);
        }
        self.app.press(Key::Select);
        self.app.start_playback_for_scene_wait();
        self.app.set_video_live(true);
        self.app.fake_event(PlayerEvent::Position(1.0));
        self.app.step(1.0 / 60.0);
    }

    fn until(&mut self, what: &str, f: impl Fn(&App) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            self.app.step(1.0 / 60.0);
            if f(&self.app) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "waited 20 s for {what}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn texts(&mut self, w: f32, h: f32) -> Vec<String> {
        self.st.begin_frame(1.0 / 60.0);
        self.app.paint(&mut self.st, w, h).text_runs()
    }

    fn show_controls(&mut self) {
        self.app.press(Key::Up);
        self.app.step(1.0 / 60.0);
        assert!(self.app.controls.overlay.visible());
    }

    fn at(&mut self, secs: i64) {
        self.clock.store(T0 + secs, Ordering::SeqCst);
        self.app.step(1.0 / 60.0);
    }
}

fn has(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|t| t.contains(needle))
}

fn info_key(a: &mut App) {
    for down in [true, false] {
        a.input(Event::Key {
            key: KeyName::Info,
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
}

fn ready(a: &App) -> bool {
    a.programme_info()
        .is_some_and(|i| i.status == GuideStatus::Ready && i.now.is_some())
}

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

fn look(r: &mut Rig, w: f32, h: f32, name: &str) -> Vec<String> {
    let mut failures = Vec::new();
    r.app.settle(0.8);
    r.st.begin_frame(1.0 / 60.0);
    let p = r.app.paint(&mut r.st, w, h);
    let boxes = r.st.r.measured_text_boxes(&p);
    for v in tv_app::scenes::violations(&boxes, w, h, 0.0) {
        failures.push(format!("{name} {w}x{h}: {v}"));
    }
    let panel_state = name.contains("panel");
    if panel_state && !boxes.iter().any(|b| b.0 == "Back") {
        failures.push(format!("{name} {w}x{h}: the panel has no Back button"));
    }
    if !panel_state && boxes.iter().any(|b| b.0 == "Back") {
        failures.push(format!("{name} {w}x{h}: Back drawn without the panel"));
    }
    if let Ok(dir) = std::env::var("TVBENCH_SHOTS") {
        r.st.r.render(&p).unwrap();
        let (fw, fh, rgba) = r.st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("programme_{name}_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
    failures
}

#[test]
fn the_radio_screen_shows_the_programme_lines_without_any_key_at_every_shape() {
    let mut failures = Vec::new();
    for (w, h) in SHAPES {
        let mut r = rig(&format!("radio{w}"), true, false);
        r.tune(0);
        r.until("the guide", ready);
        r.app.playback.session.as_mut().unwrap().audio_only = true;
        r.app.step(1.0 / 60.0);
        assert!(!r.app.controls.overlay.visible());
        let t = r.texts(w, h);
        assert!(has(&t, "Now  Evening News"), "{w}x{h}: {t:?}");
        assert!(has(&t, "08:00 to 09:00, 45 min left"), "{w}x{h}: {t:?}");
        assert!(has(&t, "Next 09:00  Weather"), "{w}x{h}: {t:?}");
        failures.extend(look(&mut r, w, h, "radio"));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_overlap_check_catches_a_card_line_over_the_back_button() {
    let boxes = vec![
        ("Next 09:00  Weather".to_string(), 100.0, 500.0, 300.0, 30.0),
        ("Back".to_string(), 200.0, 510.0, 100.0, 30.0),
    ];
    assert!(!tv_app::scenes::violations(&boxes, 1920.0, 1080.0, 0.0).is_empty());
    let apart = vec![
        ("Next 09:00  Weather".to_string(), 100.0, 500.0, 300.0, 30.0),
        ("Back".to_string(), 900.0, 510.0, 100.0, 30.0),
    ];
    assert!(tv_app::scenes::violations(&apart, 1920.0, 1080.0, 0.0).is_empty());
}

#[test]
fn the_card_and_the_panel_keep_text_apart_at_every_shape_and_state() {
    let mut failures = Vec::new();
    for (w, h) in SHAPES {
        let mut r = rig(&format!("shape{w}"), true, false);
        r.tune(0);
        r.until("the guide", ready);
        r.show_controls();
        failures.extend(look(&mut r, w, h, "next_and_progress"));
        r.app.press(Key::Right);
        failures.extend(look(&mut r, w, h, "chip_focus"));
        info_key(&mut r.app);
        failures.extend(look(&mut r, w, h, "panel"));
        r.at(3700);
        failures.extend(look(&mut r, w, h, "panel_rolled"));
        r.app.press(Key::Up);
        failures.extend(look(&mut r, w, h, "panel_tabs"));
        r.app.press(Key::Right);
        r.app.press(Key::Down);
        if !matches!(r.app.controls.overlay.focus, Focus::Menu(Menu::Stats, _)) {
            failures.push(format!("{w}x{h}: Right on the tabs did not reach Playback"));
        }
        let mut tab = look(&mut r, w, h, "playback_tab");
        tab.retain(|f| !f.contains("Back drawn without the panel"));
        failures.extend(tab);
        r.app.press(Key::Back);
        r.app.press(Key::Back);

        let mut r = rig(&format!("only{w}"), true, false);
        r.tune(1);
        r.show_controls();
        failures.extend(look(&mut r, w, h, "reading"));
        r.until("nothing", |a| {
            a.programme_info()
                .is_some_and(|i| i.status == GuideStatus::Missing)
        });
        r.app.press(Key::Up);
        failures.extend(look(&mut r, w, h, "no_guide"));
        info_key(&mut r.app);
        assert!(
            matches!(
                r.app.controls.overlay.focus,
                tv_app::overlay::Focus::Menu(tv_app::overlay::Menu::Stats, _)
            ),
            "{w}x{h}: with no guide the Info key opens the Playback tab, got {:?}",
            r.app.controls.overlay.focus
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_controls_show_now_next_and_progress_and_the_info_key_opens_the_panel_and_back_returns() {
    let mut r = rig("journey", true, false);
    r.tune(0);
    r.until("the guide for the playing channel", ready);
    r.show_controls();
    let t = r.texts(1920.0, 1080.0);
    assert!(has(&t, "Now  Evening News"), "{t:?}");
    assert!(has(&t, "08:00 to 09:00, 45 min left"), "{t:?}");
    assert!(has(&t, "Next 09:00  Weather"), "{t:?}");
    assert!(has(&t, "BBC One NI HD"), "{t:?}");
    assert_eq!(r.app.programme_info().unwrap().fraction, Some(0.25));

    info_key(&mut r.app);
    r.app.step(1.0 / 60.0);
    assert!(matches!(
        r.app.controls.overlay.focus,
        Focus::Menu(Menu::Programme, _)
    ));
    let t = r.texts(1920.0, 1080.0);
    assert!(has(&t, "The full description of the evening news"), "{t:?}");
    assert!(has(&t, "Next 09:00  Weather"), "{t:?}");
    assert!(has(&t, "Then 10:00  Late Film"), "{t:?}");
    assert!(has(&t, "Back"), "{t:?}");

    r.app.press(Key::Back);
    r.app.step(1.0 / 60.0);
    assert_eq!(r.app.controls.overlay.focus, Focus::Hidden);
    assert!(r.app.playback_is_live());
}

#[test]
fn select_on_the_zap_banner_opens_the_panel() {
    let mut r = rig("banner", true, false);
    r.tune(0);
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !ready(&r.app) && std::time::Instant::now() < deadline {
        r.app.step(0.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        ready(&r.app),
        "never reached: the guide for the playing channel"
    );
    assert!(!r.app.controls.overlay.visible());
    let t = r.texts(1920.0, 1080.0);
    assert!(
        has(&t, "Now  Evening News"),
        "the banner draws the same card: {t:?}"
    );
    r.app.press(Key::Select);
    r.app.step(1.0 / 60.0);
    assert!(matches!(
        r.app.controls.overlay.focus,
        Focus::Menu(Menu::Programme, _)
    ));
}

#[test]
fn the_bar_shows_the_fraction_at_25_50_and_99_percent() {
    let mut r = rig("fraction", true, false);
    r.tune(0);
    r.until("the guide for the playing channel", ready);
    r.show_controls();
    for (secs, fraction, left) in [
        (900, 0.25, "45 min left"),
        (1800, 0.5, "30 min left"),
        (3564, 0.99, "under 1 min left"),
    ] {
        r.at(secs);
        r.app.press(Key::Up);
        let t = r.texts(1920.0, 1080.0);
        let f = r.app.programme_info().unwrap().fraction.unwrap();
        assert!((f - fraction).abs() < 0.001, "{secs}: {f}");
        assert!(has(&t, left), "{secs}: {t:?}");
    }
}

#[test]
fn the_now_and_next_roll_over_at_the_end_time_without_a_key_press() {
    let mut r = rig("rollover", true, false);
    r.tune(0);
    r.until("the guide for the playing channel", ready);
    r.show_controls();
    r.at(3599);
    assert_eq!(
        r.app.programme_info().unwrap().now.as_ref().unwrap().title,
        "Evening News"
    );
    r.at(3600);
    let i = r.app.programme_info().unwrap();
    assert_eq!(i.now.as_ref().unwrap().title, "Weather");
    assert_eq!(i.next.as_ref().unwrap().title, "Late Film");
    assert_eq!(i.fraction, Some(0.0));
    let t = r.texts(1920.0, 1080.0);
    assert!(has(&t, "Now  Weather"), "{t:?}");
}

#[test]
fn a_channel_with_no_guide_reads_first_and_then_says_there_is_none() {
    let mut r = rig("none", false, false);
    r.gate.store(false, Ordering::SeqCst);
    r.tune(1);
    r.show_controls();
    let first = r.app.programme_info().map(|i| i.status);
    assert_eq!(first, Some(GuideStatus::Reading));
    let t = r.texts(1920.0, 1080.0);
    assert!(has(&t, "Reading the guide..."), "{t:?}");
    assert!(!has(&t, "No guide data"), "{t:?}");
    r.gate.store(true, Ordering::SeqCst);
    r.until("the guide to finish", |a| {
        a.programme_info()
            .is_some_and(|i| i.status == GuideStatus::Missing)
    });
    r.app.press(Key::Up);
    let t = r.texts(1920.0, 1080.0);
    assert!(has(&t, "No guide data for this channel"), "{t:?}");
}

#[test]
fn the_now_and_next_read_from_the_playing_stream_reach_the_open_overlay() {
    let air = captured_service_ids();
    let (_, start, end) = air[0];
    let mut r = rig("fastpath", false, true);
    r.clock.store((start + end) / 2, Ordering::SeqCst);
    r.gate.store(false, Ordering::SeqCst);
    r.tune(2);
    r.show_controls();
    assert_eq!(
        r.app.programme_info().map(|i| i.status),
        Some(GuideStatus::Reading)
    );
    r.gate.store(true, Ordering::SeqCst);
    r.until("the stream's own guide to arrive", ready);
    r.app.press(Key::Up);
    let title = r
        .app
        .programme_info()
        .unwrap()
        .now
        .as_ref()
        .unwrap()
        .title
        .clone();
    let t = r.texts(1920.0, 1080.0);
    assert!(has(&t, &format!("Now  {title}")), "{t:?}");
    assert!(r.app.controls.overlay.visible(), "the overlay stayed open");
}

#[test]
fn the_controls_and_the_overlay_hide_together() {
    let mut r = rig("hide", true, false);
    r.tune(0);
    r.until("the guide for the playing channel", ready);
    r.show_controls();
    let shown = r.texts(1920.0, 1080.0);
    assert!(has(&shown, "Now  Evening News"));
    for _ in 0..(6 * 60) {
        r.app.step(1.0 / 60.0);
    }
    assert!(!r.app.controls.overlay.visible());
    r.app.settle(0.6);
    r.app.step(1.0 / 60.0);
    let t = r.texts(1920.0, 1080.0);
    assert!(!has(&t, "45 min left"), "{t:?}");
    assert!(!has(&t, "Next 09:00"), "{t:?}");
}

#[test]
fn a_live_channel_keeps_the_loop_awake_and_the_overlay_adds_no_wake_source() {
    let mut r = rig("wake", true, false);
    r.tune(0);
    r.until("the guide for the playing channel", ready);
    let hidden = r.app.wake_sources(0, false);
    r.show_controls();
    let shown = r.app.wake_sources(0, false);
    assert!(hidden.player_active);
    assert_eq!(
        (
            hidden.pending_job,
            hidden.toast,
            hidden.screensaver,
            hidden.overlay_flow
        ),
        (
            shown.pending_job,
            shown.toast,
            shown.screensaver,
            shown.overlay_flow
        )
    );
}

fn wakes_in(r: &mut Rig, secs: u64) -> usize {
    use std::time::Instant;
    use tv_app::wake::{Wake, next_wake};
    let frame = Duration::from_micros(16_667);
    let t0 = Instant::now();
    let (mut now, mut last, mut wakes) = (t0, t0, 0);
    while now < t0 + Duration::from_secs(secs) {
        let sources = r.app.wake_sources(0, false);
        match next_wake(&sources, last, now, frame) {
            Wake::Sleep(until) => now = until,
            Wake::Redraw => {
                last = now;
                wakes += 1;
                r.app.step(1.0 / 60.0);
                now += Duration::from_micros(1);
            }
        }
    }
    wakes
}

#[test]
fn the_programme_card_adds_no_wakes_and_the_progress_still_moves_each_second() {
    let mut r = rig("wakes", true, false);
    r.tune(0);
    r.until("the guide for the playing channel", ready);
    r.app.settle(6.0);
    assert!(!r.app.controls.overlay.visible());
    let hidden = wakes_in(&mut r, 4);
    r.show_controls();
    let shown = wakes_in(&mut r, 4);
    assert!(r.app.controls.overlay.visible());
    assert_eq!(hidden, shown, "the card must not add a wake source");
    assert!(shown <= 4 * 61, "{shown}");
    let before = r.app.programme_info().unwrap().elapsed;
    r.clock.fetch_add(1, Ordering::SeqCst);
    r.app.step(1.0 / 60.0);
    let after = r.app.programme_info().unwrap().elapsed;
    assert_eq!(
        after,
        before + 1,
        "the progress follows the clock each second"
    );
}

#[test]
fn the_programme_end_is_known_so_a_wake_can_land_on_it() {
    let mut r = rig("endwake", true, false);
    r.tune(0);
    r.until("the guide for the playing channel", ready);
    let i = r.app.programme_info().unwrap();
    assert_eq!(i.remaining, 2700);
    assert_eq!(i.now.as_ref().unwrap().end_secs, T0 + 3600);
    r.at(3599);
    assert_eq!(r.app.programme_info().unwrap().remaining, 1);
    r.at(3600);
    assert_eq!(
        r.app.programme_info().unwrap().now.as_ref().unwrap().title,
        "Weather"
    );
}
