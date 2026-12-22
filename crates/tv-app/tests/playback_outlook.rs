use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::data::{Data, base_registry};
use tv_app::stage::Stage;
use tv_core::media::MediaId;
use tv_core::outlook::{DecoderCap, DecoderCaps};
use tv_core::registry::{Config, MemoryCredentials};

fn pi_caps() -> DecoderCaps {
    DecoderCaps {
        known: true,
        hardware: vec![DecoderCap {
            codec: "hevc".into(),
            profiles: vec!["main".into(), "main-10".into()],
            max_width: Some(4096),
            max_height: Some(4096),
        }],
        measured: Vec::new(),
    }
}

fn app_with(allow: Option<&str>) -> App {
    let mut r = base_registry();
    let options = allow
        .map(|v| format!("[provider.options]\nallow_transcode='{v}'\n"))
        .unwrap_or_default();
    let cfg = Config::parse(&format!(
        "[[provider]]\nid='demo'\ntype='demo'\nname='Demo library'\n{options}"
    ))
    .unwrap();
    r.build(&cfg, &MemoryCredentials::default());
    let mut a = App::with_data(Data::new(r));
    a.env.caps = pi_caps();
    a.wait_loaded();
    a.use_fake_player();
    a
}

fn open(a: &mut App) {
    a.open_details(&MediaId::new("demo", "movie-1"));
    let t = std::time::Instant::now();
    while a.details_warning().is_none() && t.elapsed() < std::time::Duration::from_secs(5) {
        a.step(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    a.settle(0.6);
}

fn frame(a: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<String> {
    for _ in 0..4 {
        a.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
    }
    a.paint(st, w, h).text_runs()
}

#[test]
fn a_video_without_a_hardware_decoder_shows_a_warning_and_never_blocks_play() {
    let mut a = app_with(None);
    open(&mut a);
    let w = a.details_warning().expect("the warning is shown");
    assert_eq!(
        w.sentence,
        "This video has no hardware decoder on this box, playback may stutter."
    );
    assert!(w.target.is_none());
    assert!(w.note.as_deref().unwrap().contains("Settings"));
    a.press(Key::Select);
    a.settle(0.2);
    assert!(a.playback.is_resolving() || a.playback.session.is_some());
    let t = std::time::Instant::now();
    while a.playback.is_resolving() && t.elapsed() < std::time::Duration::from_secs(5) {
        a.step(1.0 / 60.0);
    }
    let started = a
        .playback
        .fake
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .started
        .clone();
    assert_eq!(started.len(), 1, "Play starts the original stream");
    assert!(!started[0].0.contains("transcode"), "{started:?}");
}

#[test]
fn a_known_hardware_decoder_shows_no_warning() {
    let mut a = app_with(Some("true"));
    a.env.caps.hardware.push(DecoderCap {
        codec: "h264".into(),
        profiles: Vec::new(),
        max_width: Some(4096),
        max_height: Some(4096),
    });
    a.open_details(&MediaId::new("demo", "movie-1"));
    for _ in 0..120 {
        a.step(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(a.details_warning().is_none());
}

#[test]
fn up_and_down_reach_the_warning_and_select_on_play_transcoded_starts_the_transcode() {
    let mut a = app_with(Some("true"));
    open(&mut a);
    let w = a.details_warning().expect("the warning is shown").clone();
    let target = w.target.clone().expect("transcoding is offered");
    assert_eq!(target.codec, "hevc");
    assert_eq!((target.width, target.height), (1920, 1080));
    assert_eq!(a.focused().unwrap().0, 0);
    a.press(Key::Down);
    assert_eq!(a.focused().unwrap().0, 1, "the warning takes focus");
    a.press(Key::Select);
    assert!(
        a.playback
            .fake
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .started
            .is_empty(),
        "Select on the warning itself starts nothing"
    );
    a.press(Key::Down);
    assert_eq!(a.focused().unwrap().0, 2, "Play transcoded takes focus");
    a.press(Key::Up);
    a.press(Key::Up);
    assert_eq!(a.focused().unwrap().0, 0);
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    let t = std::time::Instant::now();
    while a.playback.is_resolving() && t.elapsed() < std::time::Duration::from_secs(5) {
        a.step(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let started = a
        .playback
        .fake
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .started
        .clone();
    assert_eq!(started.len(), 1);
    assert!(
        started[0].0.contains(&format!("q={}", target.option_id())),
        "{started:?}"
    );
    let info = a
        .playback
        .session
        .as_ref()
        .unwrap()
        .stream_info
        .clone()
        .unwrap();
    assert_eq!(info.method, tv_core::playback::PlayMethod::Transcode);
    assert!(
        a.outlook_reason()
            .unwrap()
            .starts_with("Transcoded by your choice")
    );
}

#[test]
fn play_on_the_home_hero_starts_at_once_and_a_toast_warns_without_blocking() {
    let mut a = app_with(Some("true"));
    a.settle(0.5);
    let mut guard = 0;
    while a.screen_name() != "home" || a.focused().map(|f| f.0) != Some(1) {
        a.press(Key::Down);
        guard += 1;
        assert!(guard < 6, "could not reach the hero buttons");
    }
    assert_eq!(a.focused().unwrap().1, 0);
    a.press(Key::Select);
    assert!(
        a.toast_text().is_none(),
        "no warning delays or replaces Play"
    );
    let t = std::time::Instant::now();
    while a.toast_text().is_none() && t.elapsed() < std::time::Duration::from_secs(5) {
        a.step(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let toast = a.toast_text().expect("the warning toast shows").to_string();
    assert!(
        toast.starts_with("This video has no hardware decoder"),
        "{toast}"
    );
    assert!(toast.contains("Details"), "{toast}");
    let t = std::time::Instant::now();
    while a.playback.is_resolving() && t.elapsed() < std::time::Duration::from_secs(5) {
        a.step(1.0 / 60.0);
    }
    let started = a
        .playback
        .fake
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .started
        .clone();
    assert_eq!(started.len(), 1, "Play started the original stream");
}

#[test]
fn play_on_the_home_hero_shows_no_toast_when_the_decoder_is_known() {
    let mut a = app_with(None);
    a.env.caps.hardware.push(DecoderCap {
        codec: "h264".into(),
        profiles: Vec::new(),
        max_width: Some(4096),
        max_height: Some(4096),
    });
    a.settle(0.5);
    while a.focused().map(|f| f.0) != Some(1) {
        a.press(Key::Down);
    }
    a.press(Key::Select);
    for _ in 0..150 {
        a.step(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(a.toast_text().is_none());
}

#[test]
fn back_leaves_the_details_from_the_warning_without_playing() {
    let mut a = app_with(Some("true"));
    open(&mut a);
    a.press(Key::Down);
    assert_eq!(a.focused().unwrap().0, 1);
    a.press(Key::Back);
    a.settle(1.0);
    assert_eq!(a.details_open(), 0);
    assert!(
        a.playback
            .fake
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .started
            .is_empty()
    );
}

#[test]
fn the_choice_is_kept_for_the_title_and_shown_as_the_reason_line_in_the_info_panel() {
    let mut a = app_with(Some("true"));
    open(&mut a);
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    let t = std::time::Instant::now();
    while a.playback.is_resolving() && t.elapsed() < std::time::Duration::from_secs(5) {
        a.step(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let choice = a.env.choices.get(&MediaId::new("demo", "movie-1")).unwrap();
    assert!(matches!(
        choice,
        tv_core::outlook::Choice::Transcoded { .. }
    ));
    a.controls.info_age = f32::MAX;
    a.controls.outlook_reason = a.outlook_reason();
    a.toggle_info();
    a.settle(0.3);
    let info = a.controls.info.as_ref().unwrap();
    let why = info.value_in("Playback", "Outlook").unwrap();
    assert!(why.starts_with("Transcoded by your choice"), "{why}");
}

#[test]
fn the_warning_row_fits_at_every_size_and_phone_width() {
    let sizes = [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
        (412.0, 900.0),
    ];
    for allow in [None, Some("true")] {
        for (w, h) in sizes {
            let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
            let mut a = app_with(allow);
            open(&mut a);
            let texts = frame(&mut a, &mut st, w, h);
            if let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") {
                let p = a.paint(&mut st, w, h);
                st.r.render(&p).unwrap();
                let (fw, fh, rgba) = st.r.read_rgba().unwrap();
                let name = format!(
                    "outlook-{}-{}x{}.png",
                    if allow.is_some() { "offer" } else { "off" },
                    w as u32,
                    h as u32
                );
                let path = std::path::Path::new(&dir).join(name);
                glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
            }
            assert!(
                texts.iter().any(|t| t.contains("no hardware decoder")),
                "{w}x{h}: {texts:?}"
            );
            let p = a.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            let warn: Vec<_> = boxes
                .iter()
                .filter(|b| b.0.contains("no hardware decoder"))
                .collect();
            assert_eq!(warn.len(), 1);
            let b = warn[0];
            assert!(b.1 >= -1.0 && b.1 + b.3 <= w + 1.0, "{w}x{h}: {b:?}");
            if allow.is_some() {
                assert!(texts.iter().any(|t| t.starts_with("Play transcoded")));
            }
        }
    }
}
