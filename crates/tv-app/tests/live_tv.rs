use std::sync::Arc;
use std::time::Duration;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::scenes::violations;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, GuideCache, GuideEntry, Kind, Service};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::status::FrontendStatus;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

struct FakeBackend {
    busy: bool,
}

impl TunerBackend for FakeBackend {
    fn kind(&self) -> &'static str {
        "fake"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 2)],
        })
    }
    fn open(&self, _: &Tune, _: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        Err(TunerError::Busy)
    }
    fn stream_url(&self, _: &Tune, _: &[u16]) -> String {
        "http://127.0.0.1:1/".into()
    }
    fn frontends(&self) -> Result<Vec<FrontendStatus>, TunerError> {
        Ok(vec![
            FrontendStatus {
                index: 0,
                name: "TurboSight TBS 6522".into(),
                system: Some(System::DvbS2),
                in_use: true,
                freq_khz: 10_847_000,
                reading: Reading {
                    locked: true,
                    strength: 80,
                    quality: 66,
                },
                has_reading: true,
            },
            FrontendStatus {
                index: 1,
                name: "TurboSight TBS 6522".into(),
                system: None,
                in_use: self.busy,
                freq_khz: 0,
                reading: Reading::default(),
                has_reading: false,
            },
        ])
    }
}

fn service(key: &str, name: &str, number: u32, sid: u16, scrambled: bool) -> Service {
    Service {
        key: key.into(),
        name: name.into(),
        number,
        kind: Kind::Tv,
        scrambled,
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

fn app(name: &str) -> App {
    let dir = std::env::temp_dir().join(format!("tvb-live-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir.clone()));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    ChannelBook {
        services: vec![
            service("a", "BBC One NI HD", 1, 100, false),
            service("b", "Pay Movies", 2, 101, true),
            service("c", "CBBC HD", 3, 102, false),
        ],
        ..ChannelBook::default()
    }
    .save(&book::path_for("sat"))
    .unwrap();
    GuideCache {
        fetched_at: now,
        entries: vec![
            GuideEntry {
                service_id: 100,
                start: now - 600,
                end: now + 1200,
                title: "Evening News".into(),
                text: String::new(),
                genre: String::new(),
                rating: String::new(),
                crid_series: String::new(),
                crid_episode: String::new(),
                image_url: String::new(),
            },
            GuideEntry {
                service_id: 100,
                start: now + 1200,
                end: now + 3000,
                title: "Weather".into(),
                text: String::new(),
                genre: String::new(),
                rating: String::new(),
                crid_series: String::new(),
                crid_episode: String::new(),
                image_url: String::new(),
            },
        ],
    }
    .save(&book::guide_path_for("sat"))
    .unwrap();
    let mut r = Registry::new();
    let entry = ProviderEntry {
        id: "sat".into(),
        kind: "tuner".into(),
        enabled: true,
        name: Some("Dish".into()),
        url: None,
        path: None,
        credentials: None,
        options: Default::default(),
    };
    r.add_instance(
        entry,
        Arc::new(Tuner::new(
            "sat",
            "Dish",
            Arc::new(FakeBackend { busy: false }),
        )),
    );
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.wait_loaded();
    a
}

fn wait_panel_rows(a: &mut App, n: usize) {
    for _ in 0..400 {
        a.step(1.0 / 60.0);
        if a.panel_rows().len() >= n {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("panel never filled: {:?}", a.panel_rows());
}

fn wait_live(a: &mut App, n: usize) {
    for _ in 0..400 {
        a.step(1.0 / 60.0);
        if a.live_view().is_some_and(|v| {
            !v.loading && v.model.count() >= n && v.model.channels().iter().all(|c| c.guide_loaded)
        }) {
            a.settle(0.3);
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the live screen never filled");
}

fn page(a: &mut App, key: KeyName) {
    for down in [true, false] {
        a.input(Event::Key {
            key,
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
}

fn started_urls(a: &App) -> Vec<String> {
    a.fake_started().into_iter().map(|s| s.0).collect()
}

#[test]
fn journey_open_live_tv_pick_a_channel_zap_and_go_back() {
    let mut a = app("journey");
    a.open_tab(tv_app::nav::Destination::Live.index());
    wait_live(&mut a, 3);
    assert_eq!(a.screen_name(), "live");
    {
        let v = a.live_view().unwrap();
        assert!(!v.chips_focus);
        assert_eq!(v.model.focused_channel().unwrap().name, "BBC One NI HD");
        assert_eq!(v.model.focused_event().unwrap().title, "Evening News");
    }
    a.press(Key::Right);
    assert_eq!(
        a.live_view().unwrap().model.focused_event().unwrap().title,
        "Weather"
    );
    a.press(Key::Left);

    a.press(Key::Down);
    a.press(Key::Select);
    assert!(
        a.live_view().is_some(),
        "an encrypted channel must not play"
    );
    assert!(a.toast_text().unwrap_or("").contains("Encrypted"));
    assert!(started_urls(&a).is_empty());

    a.press(Key::Up);
    a.press(Key::Select);
    a.start_playback_for_scene_wait();
    assert_eq!(started_urls(&a).len(), 1, "{:?}", started_urls(&a));
    assert!(started_urls(&a)[0].contains("pids=100"));
    a.fake_event(PlayerEvent::Position(1.0));
    a.settle(0.2);
    assert!(a.playback_is_live());

    page(&mut a, tv_core::remote::evdev_key(402).unwrap());
    for _ in 0..200 {
        a.step(1.0 / 60.0);
        if started_urls(&a).len() >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let urls = started_urls(&a);
    assert_eq!(urls.len(), 2, "{urls:?}");
    assert!(
        urls[1].contains("pids=102"),
        "channel up skips the encrypted one: {urls:?}"
    );

    page(&mut a, tv_core::remote::evdev_key(403).unwrap());
    for _ in 0..200 {
        a.step(1.0 / 60.0);
        if started_urls(&a).len() >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(started_urls(&a)[2].contains("pids=100"));

    a.press(Key::Back);
    a.press(Key::Back);
    a.settle(0.3);
    assert!(!a.playback_is_live());
}

#[test]
fn the_tuner_screen_lists_each_frontend_with_in_use_and_readings() {
    let mut a = app("tuner");
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a.go_to_settings_row(Pref::TunerStatus);
    a.press(Key::Select);
    assert!(a.panel_open());
    wait_panel_rows(&mut a, 2);
    let rows = a.panel_rows();
    assert!(rows[0].detail.contains("DVB-S2"), "{:?}", rows[0]);
    assert!(
        rows[0].detail.contains("In use by another client"),
        "{:?}",
        rows[0]
    );
    assert_eq!(rows[0].meter, Some(66));
    assert!(rows[1].meter.is_none() || rows[1].detail.contains("another"));
    a.press(Key::Back);
    assert!(!a.panel_open());
}

#[test]
fn the_info_panel_shows_signal_and_zap_time_for_a_live_channel() {
    let mut a = app("info");
    a.open_channels();
    wait_live(&mut a, 3);
    a.press(Key::Select);
    a.start_playback_for_scene_wait();
    a.fake_event(PlayerEvent::Position(1.0));
    for _ in 0..300 {
        a.step(1.0 / 60.0);
        if a.signal_seen() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(a.signal_seen(), "no signal reading reached the player");
    a.toggle_stats();
    a.step(1.0 / 60.0);
    let text = a.info_text();
    assert!(text.contains("80 percent, quality 66, locked"), "{text}");
    assert!(text.contains("Zap time"), "{text}");
}

#[test]
fn live_screens_fit_at_every_size_and_write_stills() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let shots = std::env::var("TVBENCH_SHOTS").ok();
    let mut failures = Vec::new();
    let sizes = [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
    ];
    for (name, tuner) in [("channels", false), ("tuner", true)] {
        for (w, h) in sizes {
            let mut a = app(&format!("{name}{w}"));
            if tuner {
                a.open_tuner();
                wait_panel_rows(&mut a, 2);
            } else {
                a.open_channels();
                wait_live(&mut a, 3);
            }
            for _ in 0..6 {
                a.settle(0.3);
                st.begin_frame(1.0 / 60.0);
                let _ = a.paint(&mut st, w, h);
            }
            let p = a.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            for v in violations(&boxes, w, h, 0.0) {
                failures.push(format!("{name} {w}x{h}: {v}"));
            }
            if boxes.len() < 4 {
                failures.push(format!("{name} {w}x{h}: only {} texts drawn", boxes.len()));
            }
            if let Some(dir) = &shots {
                st.r.render(&p).unwrap();
                let (fw, fh, rgba) = st.r.read_rgba().unwrap();
                let path = std::path::Path::new(dir).join(format!("live_{name}_{w}x{h}.png"));
                glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
