#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;
use tv_app::stage::Stage;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, GuideCache, GuideEntry, Kind, Service};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::status::FrontendStatus;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

const RTE: &[u8] = include_bytes!("data/synth_radio_mp2.ts");
const BBC: &[u8] = include_bytes!("data/synth_radio_aac.ts");

fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut buf = [0u8; 1024];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if head.contains("GET /bbc") { BBC } else { RTE };
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.0 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\n\r\n",
                        body.len()
                    )
                    .as_bytes(),
                );
                let _ = stream.write_all(body);
            });
        }
    });
    base
}

struct FakeBackend;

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
        Ok(vec![FrontendStatus {
            index: 0,
            name: "Fake".into(),
            system: Some(System::DvbS2),
            in_use: false,
            freq_khz: 0,
            reading: Reading {
                locked: true,
                strength: 80,
                quality: 66,
            },
            has_reading: true,
        }])
    }
}

fn service(key: &str, name: &str, number: u32, sid: u16, kind: Kind, url: String) -> Service {
    Service {
        key: key.into(),
        name: name.into(),
        number,
        kind,
        scrambled: false,
        service_id: sid,
        tune: Some(Tune::satellite(
            12_148_500,
            tv_providers::tuner::Polarisation::Horizontal,
            27_500,
            true,
        )),
        pids: vec![0, 17, 18, 292, 2325, 3840, 3841, 3842, 3843, 3844],
        url: Some(url),
        provider: String::new(),
        bouquets: Vec::new(),
        lcn: None,
        hd: false,
    }
}

fn app(name: &str, gpu: Arc<Gpu>, st: &mut Stage) -> App {
    let base = serve();
    let dir = std::env::temp_dir().join(format!("tvb-radio-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    ChannelBook {
        services: vec![
            service(
                "a",
                "RTE Radio 1",
                1,
                5261,
                Kind::Radio,
                format!("{base}/rte"),
            ),
            service(
                "b",
                "BBC R4 Extra",
                2,
                10339,
                Kind::Radio,
                format!("{base}/bbc"),
            ),
            service("c", "RTE 2FM", 3, 5262, Kind::Radio, format!("{base}/rte")),
            service("d", "RTE One", 4, 5300, Kind::Tv, format!("{base}/tv")),
        ],
        ..ChannelBook::default()
    }
    .save(&book::path_for("sat"))
    .unwrap();
    GuideCache {
        fetched_at: now,
        entries: vec![GuideEntry {
            service_id: 5261,
            start: now - 600,
            end: now + 1200,
            title: "Morning Ireland".into(),
            text: String::new(),
            genre: String::new(),
            rating: String::new(),
            crid_series: String::new(),
            crid_episode: String::new(),
            image_url: String::new(),
        }],
    }
    .save(&book::guide_path_for("sat"))
    .unwrap();
    let mut r = Registry::new();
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
        Arc::new(Tuner::new("sat", "Dish", Arc::new(FakeBackend))),
    );
    let mut a = App::with_data(Data::new(r));
    a.use_lumina(gpu, st);
    a.wait_loaded();
    a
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

fn wait_for(a: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(30) {
        a.step(1.0 / 60.0);
        if done(a) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let s = a
        .playback
        .session
        .as_ref()
        .map(|s| (s.title.clone(), s.phase.clone(), s.audio_only, s.position));
    panic!(
        "timed out waiting for {what}: {s:?} {:?} toast {:?}",
        a.playback.player.audio_reading(),
        a.toast_text()
    );
}

fn frames(a: &App) -> u64 {
    a.playback
        .player
        .audio_reading()
        .map(|r| r.frames)
        .unwrap_or(0)
}

fn playing_title(a: &App) -> String {
    a.playback
        .session
        .as_ref()
        .map(|s| s.title.clone())
        .unwrap_or_default()
}

fn paint_still(a: &mut App, st: &mut Stage, w: f32, h: f32, name: &str) -> Vec<u8> {
    for _ in 0..6 {
        a.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
    }
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    if let Ok(dir) = std::env::var("TVBENCH_SHOTS") {
        let path = std::path::Path::new(&dir).join(format!("{name}_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
    rgba
}

fn distinct_colours(rgba: &[u8]) -> usize {
    let mut seen = std::collections::HashSet::new();
    for px in rgba.as_chunks::<4>().0.iter().step_by(7) {
        seen.insert([px[0], px[1], px[2]]);
        if seen.len() > 64 {
            break;
        }
    }
    seen.len()
}

#[test]
fn radio_services_play_with_a_radio_screen_zap_between_radio_only_and_go_back() {
    let Ok(gpu) = Gpu::headless().map(Arc::new) else {
        eprintln!("skipped: no gpu");
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut a = app("journey", gpu, &mut st);
    a.open_tab(tv_app::nav::Destination::Live.index());
    wait_for(&mut a, "the live screen", |a| {
        a.live_view()
            .is_some_and(|v| !v.loading && v.model.count() >= 4)
    });
    a.settle(0.3);
    a.press(Key::Select);
    wait_for(&mut a, "decoded radio audio", |a| frames(a) > 24_000);
    assert_eq!(playing_title(&a), "RTE Radio 1");
    let s = a.playback.session.as_ref().unwrap();
    assert!(s.audio_only);
    assert!(s.live);
    let reading = a.playback.player.audio_reading().unwrap();
    println!("RADIO audio sink {reading:?}");
    assert!(
        reading.rms > 0.002 || reading.peak > 0.01,
        "silence: {reading:?}"
    );
    wait_for(&mut a, "a position", |a| {
        a.playback
            .session
            .as_ref()
            .is_some_and(|s| s.position > 0.0)
    });
    wait_for(&mut a, "the audio track", |a| {
        a.playback
            .session
            .as_ref()
            .is_some_and(|s| s.audio.iter().any(|t| t.codec.as_deref() == Some("mp2")))
    });

    a.toggle_stats();
    a.step(1.0 / 60.0);
    let text = a.info_text();
    assert!(text.contains("MPEG-TS"), "{text}");
    assert!(text.contains("none, audio only"), "{text}");
    assert!(text.contains("MP2"), "{text}");
    assert!(!text.contains("Decoded"), "{text}");
    a.toggle_stats();

    let wide = paint_still(&mut a, &mut st, 1280.0, 720.0, "radio_screen");
    assert!(distinct_colours(&wide) > 8, "the radio screen is blank");
    let phone = paint_still(&mut a, &mut st, 390.0, 844.0, "radio_screen");
    assert!(
        distinct_colours(&phone) > 8,
        "the phone radio screen is blank"
    );

    page(&mut a, KeyName::PageUp);
    wait_for(&mut a, "zap up to the next radio", |a| {
        playing_title(a) == "BBC R4 Extra" && frames(a) > 24_000
    });
    page(&mut a, KeyName::PageUp);
    wait_for(&mut a, "zap up again", |a| {
        playing_title(a) == "RTE 2FM" && frames(a) > 24_000
    });
    page(&mut a, KeyName::PageUp);
    wait_for(&mut a, "zap wraps over the TV channel", |a| {
        playing_title(a) == "RTE Radio 1" && frames(a) > 24_000
    });
    page(&mut a, KeyName::PageDown);
    wait_for(&mut a, "zap down", |a| {
        playing_title(a) == "RTE 2FM" && frames(a) > 24_000
    });

    a.press(Key::Back);
    a.press(Key::Back);
    a.settle(0.3);
    assert!(!a.playback_is_live());
    assert!(a.live_view().is_some());
}

#[test]
fn the_video_path_never_starts_an_audio_only_service() {
    let Ok(gpu) = Gpu::headless().map(Arc::new) else {
        eprintln!("skipped: no gpu");
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    let base = serve();
    let mut player = LuminaPlayer::new(gpu, glass_bench_render::SCENE_FORMAT);
    player.start(&format!("{base}/rte"), 0).unwrap();
    let t = Instant::now();
    let mut positions = 0;
    let mut failed = None;
    while t.elapsed() < Duration::from_secs(10) {
        for e in player.poll() {
            match e {
                PlayerEvent::Position(_) => positions += 1,
                PlayerEvent::Failed(m) => failed = Some(m),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    player.stop();
    assert_eq!(positions, 0, "the video path played an audio only stream");
    println!("RED video path on audio only TS: positions {positions}, failed {failed:?}");
}

#[test]
fn probe_threads_never_own_the_player_state() {
    let Ok(gpu) = Gpu::headless().map(Arc::new) else {
        eprintln!("skipped: no gpu");
        return;
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/stall", listener.local_addr().unwrap());
    let mut player = LuminaPlayer::new(gpu, glass_bench_render::SCENE_FORMAT);
    player.start(&url, 0).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        player.shared_handles(),
        1,
        "a probe thread keeps the renderer alive past the player"
    );
    drop(player);
}
