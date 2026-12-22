use std::sync::Arc;
use std::time::Duration;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use lumina_video_core::player_api::{DeinterlaceReading, PipelineReading, PlayerEvent};
use lumina_video_core::stream_scan::{Interlace, StreamFacts};
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::stage::Stage;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, GuideCache, Kind, Service};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::status::FrontendStatus;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

struct Backend;

impl TunerBackend for Backend {
    fn kind(&self) -> &'static str {
        "fake"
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
    fn frontends(&self) -> Result<Vec<FrontendStatus>, TunerError> {
        Ok(vec![FrontendStatus {
            index: 0,
            name: "TurboSight TBS 6522".into(),
            system: Some(System::DvbS2),
            in_use: true,
            freq_khz: 10_788_000,
            reading: Reading {
                locked: true,
                strength: 82,
                quality: 80,
            },
            has_reading: true,
        }])
    }
}

const CHANNEL_URL: &str = "http://10.100.2.228:8875/?src=1&freq=10788&pol=v&ro=0.35&msys=dvbs2&mtype=8psk&plts=on&sr=23000&pids=0,17,18,256";

fn app(name: &str, url: &str) -> App {
    let dir = std::env::temp_dir().join(format!("tvb-panel-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir));
    ChannelBook {
        services: vec![Service {
            key: "a".into(),
            name: "BBC One SW HD".into(),
            number: 1,
            kind: Kind::Tv,
            scrambled: false,
            service_id: 10341,
            tune: Some(Tune::satellite(
                10_788_000,
                tv_providers::tuner::Polarisation::Vertical,
                23_000,
                true,
            )),
            pids: vec![0, 17, 18, 256],
            url: Some(url.to_string()),
            provider: String::new(),
            bouquets: Vec::new(),
            lcn: None,
            hd: false,
        }],
        ..ChannelBook::default()
    }
    .save(&book::path_for("sat"))
    .unwrap();
    GuideCache::default()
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
        Arc::new(Tuner::new("sat", "Dish", Arc::new(Backend))),
    );
    let mut a = App::with_data(Data::new(r));
    a.wait_loaded();
    a
}

fn wait_rows(a: &mut App, n: usize) {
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

fn live_reading() -> PipelineReading {
    PipelineReading {
        decoded_size: Some((1920, 1080)),
        fps: Some(50.0),
        dropped_frames: Some(0),
        late_frames: Some(0),
        buffer_percent: Some(100),
        facts: Some(StreamFacts {
            container: Some("mpegts".into()),
            video_codec: Some("h264".into()),
            profile: Some("High".into()),
            level: Some(4.0),
            width: Some(1920),
            height: Some(1080),
            frame_rate: Some(25.0),
            interlace: Some(Interlace::TopFirst),
            bitrate: Some(8_543_040),
        }),
        scan: Some(Interlace::TopFirst),
        deinterlaced: Some(DeinterlaceReading {
            method: "motion adaptive",
            cost_ms: Some(0.3),
            frame_fps: 25.0,
        }),
        ..Default::default()
    }
}

fn open_panel(a: &mut App) {
    a.open_channels();
    wait_rows(a, 1);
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
    assert!(a.signal_seen());
}

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        a.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
    }
}

#[test]
fn no_row_of_a_live_channel_panel_is_ellipsised_at_720p_and_phone_width() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    for (w, h) in [(1280.0f32, 720.0f32), (390.0, 844.0)] {
        let mut a = app(&format!("fit{w}"), CHANNEL_URL);
        a.use_fake_player();
        open_panel(&mut a);
        a.set_video_live(true);
        a.fake_event(PlayerEvent::Position(2.0));
        a.playback.fake.as_ref().unwrap().lock().unwrap().reading = live_reading();
        a.controls.info_age = f32::MAX;
        a.toggle_stats();
        frames(&mut a, &mut st, w, h, 4);
        a.controls.info_age = f32::MAX;
        frames(&mut a, &mut st, w, h, 4);
        let text = a.info_text();
        for needle in [
            "MPEG-TS",
            "Live, satellite",
            "H.264 High level 4",
            "1920x1080 at 25 fps",
            "Interlaced, top field first, deinterlaced",
            "50 fps shown, 25i source, deinterlaced",
            "10788 MHz V, 23000 ks/s",
            "82 percent, quality 80, locked",
            "8.5 Mbps",
        ] {
            assert!(
                text.contains(needle),
                "{w}x{h}: {needle} missing in\n{text}"
            );
        }
        let rows = tv_app::info_panel::flat_rows(a.controls.info.as_ref().unwrap());
        for i in 0..rows.len() {
            a.controls.overlay.focus =
                tv_app::overlay::Focus::Menu(tv_app::overlay::Menu::Stats, i);
            frames(&mut a, &mut st, w, h, 2);
            let p = a.paint(&mut st, w, h);
            let cut = st.r.truncated_texts(&p);
            for row in &rows {
                if !row.value.is_empty() && cut.contains(&row.value) {
                    failures.push(format!(
                        "{w}x{h}: row {} {:?} is ellipsised",
                        row.label, row.value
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
#[ignore]
fn real_capture_panel_stills() {
    let Ok(url) = std::env::var("TVB_PANEL_URL") else {
        eprintln!("set TVB_PANEL_URL to an http url of the capture");
        return;
    };
    let out = std::env::var("TVB_PANEL_OUT").unwrap_or_else(|_| "/tmp".into());
    let gpu = Arc::new(Gpu::headless().unwrap());
    lumina_video_core::audio_output::set_null_output(true);
    for (w, h) in [(1280.0f32, 720.0f32), (390.0, 844.0)] {
        let mut st = Stage::with_gpu(gpu.clone()).unwrap();
        let mut a = app(&format!("real{w}"), &url);
        a.use_lumina(gpu.clone(), &mut st);
        if std::env::var("TVB_PANEL_MODE").as_deref() == Ok("off") {
            a.env.settings.deinterlace.mode = lumina_video_core::deinterlace::policy::Mode::Off;
            a.deinterlace_changed();
        }
        a.open_channels();
        wait_rows(&mut a, 1);
        a.press(Key::Select);
        let t = std::time::Instant::now();
        while t.elapsed() < Duration::from_secs(14) {
            a.step(1.0 / 30.0);
            st.begin_frame(1.0 / 30.0);
            let _ = a.paint(&mut st, w, h);
            std::thread::sleep(Duration::from_millis(30));
        }
        a.toggle_stats();
        for _ in 0..20 {
            a.controls.info_age = f32::MAX;
            a.step(1.0 / 30.0);
            st.begin_frame(1.0 / 30.0);
            let _ = a.paint(&mut st, w, h);
            std::thread::sleep(Duration::from_millis(30));
        }
        let p = a.paint(&mut st, w, h);
        let cut = st.r.truncated_texts(&p);
        println!("{w}x{h} info text:\n{}\ncut texts: {cut:?}", a.info_text());
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&out).join(format!(
            "panel_{}_{w}x{h}.png",
            std::env::var("TVB_PANEL_MODE").unwrap_or_else(|_| "auto".into())
        ));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}
