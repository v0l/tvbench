use std::sync::Arc;

use glasswork_core::focus::Key;
use glasswork_core::geom::Rect;
use glasswork_core::input::{Event, KeyName, Mods};
use glasswork_render::Gpu;
use lumina_video_core::player_api::{DecoderPick, PipelineReading, PlayerEvent, Track};
use tv_app::app::App;
use tv_app::overlay::{Chip, Focus, Menu};
use tv_app::scenes::{rect_violations, violations};
use tv_app::stage::Stage;
use tv_core::colour::{ColourInfo, VideoRange};
use tv_core::media::MediaId;
use tv_core::playback::{PlayMethod, PlayReport, StreamInfo};

const SIZES: [(f32, f32); 15] = [
    (650.0, 300.0),
    (660.0, 450.0),
    (360.0, 640.0),
    (390.0, 844.0),
    (412.0, 900.0),
    (640.0, 360.0),
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
    (5120.0, 1440.0),
    (1080.0, 1920.0),
    (1280.0, 800.0),
    (1278.0, 1390.0),
];

const REASONS: [&str; 8] = [
    "ContainerNotSupported",
    "VideoCodecNotSupported",
    "AudioCodecNotSupported",
    "AudioChannelsNotSupported",
    "SubtitleCodecNotSupported",
    "ContainerBitrateExceedsLimit",
    "DirectPlayError",
    "UnknownAudioStreamInfo",
];

fn tracks() -> Vec<Track> {
    let mut audio = Track::new(0, "audio");
    audio.lang = Some("日本語 オリジナル音声 ステレオ 長い名前のテスト".into());
    audio.codec = Some("truehd".into());
    audio.channels = Some(8);
    audio.sample_rate = Some(48_000);
    audio.bitrate = Some(4_608_000);
    audio.selected = true;
    audio.default = true;
    let mut sub = Track::new(0, "sub");
    sub.lang = Some("العربية، الدبلجة الكاملة للفيلم الطويل".into());
    sub.codec = Some("hdmv_pgs_subtitle".into());
    vec![audio, sub]
}

fn long_stream() -> StreamInfo {
    StreamInfo {
        container: Some("matroska,webm,extra-long-container-name".into()),
        video_codec: Some("hevc".into()),
        audio_codec: Some("truehd".into()),
        width: Some(3840),
        height: Some(2160),
        bitrate: Some(86_400_000),
        method: PlayMethod::Transcode,
        reason: None,
        colour: Some(ColourInfo::new(VideoRange::Hdr10Plus)),
        video_profile: Some("Main 10 Tier High Extended Range".into()),
        video_level: Some(5.1),
        frame_rate: Some(23.976),
        bit_depth: Some(10),
    }
}

fn start(w: f32, h: f32) -> (App, Stage) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    app.use_fake_player();
    app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    app.wait_loaded();
    app.set_video_live(true);
    app.fake_event(PlayerEvent::Duration(600.0));
    app.fake_event(PlayerEvent::Position(2.0));
    app.fake_event(PlayerEvent::Tracks(tracks()));
    frame(&mut app, &mut st, w, h, 3);
    (app, st)
}

fn frame(app: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
}

fn press_info_key(app: &mut App, key: KeyName) {
    for down in [true, false] {
        app.input(Event::Key {
            key,
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
}

fn fill_awkward(app: &mut App) {
    let fake = app.playback.fake.as_ref().unwrap().clone();
    fake.lock().unwrap().reading = PipelineReading {
        decoder: Some(DecoderPick::named(
            "hwmedia:v4l2 with-a-very-long-backend-name on /dev/video19",
            true,
        )),
        decoded_size: Some((1920, 1080)),
        fps: Some(23.97),
        dropped_frames: Some(12),
        late_frames: Some(340),
        buffer_percent: Some(87),
        average_bitrate: Some(61_300_000),
        audio_out: Some(lumina_video_core::player_api::AudioOut {
            passthrough: false,
            codec: "TrueHD".into(),
            channels: 2,
            atmos: false,
            sample_rate: Some(48_000),
        }),
        ..Default::default()
    };
    let s = app.playback.session.as_mut().unwrap();
    s.stream_info = Some(long_stream());
    app.playback.set_report(PlayReport {
        method: Some(PlayMethod::Transcode),
        video_direct: Some(false),
        audio_direct: Some(false),
        reasons: REASONS.iter().map(|r| r.to_string()).collect(),
        ..PlayReport::unknown()
    });
    app.controls.subtitle_track = Some(0);
    app.controls.info_age = f32::MAX;
}

fn open_with_i(app: &mut App, st: &mut Stage, w: f32, h: f32) {
    press_info_key(app, KeyName::Char('i'));
    frame(app, st, w, h, 1);
    fill_awkward(app);
    frame(app, st, w, h, 3);
    assert!(
        matches!(app.controls.overlay.focus, Focus::Menu(Menu::Stats, _)),
        "focus was {:?}",
        app.controls.overlay.focus
    );
}

#[test]
fn the_panel_fits_every_window_from_a_phone_to_a_wide_desktop() {
    let mut bad = Vec::new();
    for w in [
        360.0, 420.0, 500.0, 560.0, 650.0, 660.0, 700.0, 800.0, 960.0,
    ] {
        for h in [250.0, 300.0, 360.0, 450.0, 560.0, 640.0, 720.0, 900.0] {
            let (mut app, mut st) = start(w, h);
            open_with_i(&mut app, &mut st, w, h);
            frame(&mut app, &mut st, w, h, 6);
            let p = app.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            let panel = app.player_hits.menu_rect.expect("the panel is painted");
            let lay = tv_app::layout::Layout::new(w, h, 0);
            let inside = |x: f32, r: f32| x >= panel.x - 1.0 && r <= panel.right() + 1.0;
            for b in &boxes {
                if b.2 >= panel.y
                    && b.2 <= panel.bottom()
                    && b.1 >= panel.x
                    && b.1 < panel.right()
                    && !inside(b.1, b.1 + b.3)
                {
                    bad.push(format!("{w}x{h}: {:?} leaves the panel", b.0));
                }
            }
            if panel.x < -1.0 || panel.right() > lay.w + 1.0 || panel.bottom() > lay.h + 1.0 {
                bad.push(format!("{w}x{h}: panel {panel:?} leaves the window"));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} problems: {:?}",
        bad.len(),
        &bad[..bad.len().min(12)]
    );
}

#[test]
fn hovering_never_scrolls_the_panel_but_the_wheel_does() {
    let (w, h) = (660.0, 450.0);
    let (mut app, mut st) = start(w, h);
    open_with_i(&mut app, &mut st, w, h);
    frame(&mut app, &mut st, w, h, 4);
    let lay = tv_app::layout::Layout::new(w, h, 0);
    let at = |r: Rect| glasswork_core::input::Point {
        x: (r.x + r.w * 0.5) * lay.scale,
        y: (r.y + r.h * 0.5) * lay.scale,
    };
    let area = app.player_hits.list_area[0];
    let wheel = |app: &mut App, dy: f32| {
        app.input(Event::PointerMoved(at(area)));
        app.input(Event::Wheel {
            dx: 0.0,
            dy,
            lines: true,
            mods: Mods::default(),
        });
    };
    wheel(&mut app, -3.0);
    frame(&mut app, &mut st, w, h, 3);
    let held = app.controls.info_scroll[0].offset();
    assert!(held > 0.0, "the wheel scrolls the panel");
    for _ in 0..3 {
        let rows: Vec<Rect> = app.player_hits.menu.iter().map(|(_, r)| *r).collect();
        assert!(!rows.is_empty());
        for r in rows {
            app.input(Event::PointerMoved(at(r)));
            frame(&mut app, &mut st, w, h, 3);
            assert_eq!(
                app.controls.info_scroll[0].offset(),
                held,
                "hover moved the list"
            );
        }
    }
    app.press(Key::Down);
    frame(&mut app, &mut st, w, h, 3);
    assert!(
        app.controls.info_scroll[0].following(),
        "a key follows the focus again"
    );
}

#[test]
fn the_debug_osd_stills_show_the_shown_rows_without_feed_rows() {
    let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") else {
        return;
    };
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let (mut app, mut st) = start(w, h);
        let fake = app.playback.fake.as_ref().unwrap().clone();
        fake.lock().unwrap().reading = PipelineReading {
            decoder: Some(DecoderPick::named("hwmedia:nvidia on GPU 1", true)),
            dropped_frames: Some(2),
            late_frames: Some(0),
            shown: Some(lumina_video_core::present_meter::ShownReading {
                shown_fps: 24.9,
                interval_p50_ms: 40.0,
                interval_p95_ms: 48.7,
                interval_max_ms: 56.6,
                shown: 602,
                decoded: 604,
                unseen: 0,
                held: 3,
                expected_held: 3,
                unexpected_held: 0,
                source_fps: Some(25.0),
                refresh_hz: Some(120.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        app.toggle_debug_osd();
        frame(&mut app, &mut st, w, h, 6);
        let text = app
            .debug_osd
            .lines(app.play_stats().as_ref(), "12:00")
            .join("\n");
        assert!(
            text.contains("shown interval") && !text.contains("send gap"),
            "{text}"
        );
        let p = app.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("osd_{}x{}.png", w as u32, h as u32));
        glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[test]
fn the_panel_stills_at_the_reported_sizes() {
    let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") else {
        return;
    };
    for (w, h) in SIZES {
        let (mut app, mut st) = start(w, h);
        open_with_i(&mut app, &mut st, w, h);
        frame(&mut app, &mut st, w, h, 6);
        let p = app.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("info_{}x{}.png", w as u32, h as u32));
        glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[test]
fn the_now_playing_and_transport_stills_at_both_sizes() {
    let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") else {
        return;
    };
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0), (1920.0, 1080.0)] {
        let (mut app, mut st) = start(w, h);
        app.env.settings.reduced = true;
        app.set_video_live(false);
        frame(&mut app, &mut st, w, h, 6);
        let p = app.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path =
            std::path::Path::new(&dir).join(format!("nowplaying_{}x{}.png", w as u32, h as u32));
        glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();

        app.set_video_live(true);
        app.press(glasswork_core::focus::Key::Select);
        frame(&mut app, &mut st, w, h, 6);
        let p = app.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path =
            std::path::Path::new(&dir).join(format!("transport_{}x{}.png", w as u32, h as u32));
        glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

fn now_playing_pixels(w: f32, h: f32) -> (u32, u32, Vec<u8>) {
    let (mut app, mut st) = start(w, h);
    tv_app::stills::freeze(&mut app);
    app.set_video_live(false);
    app.env.settings.reduced = true;
    let mut calm = 0;
    let mut last = Vec::new();
    while calm < 3 {
        frame(&mut app, &mut st, w, h, 30);
        let p = app.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let now = st.r.read_rgba().unwrap().2;
        calm = if st.tex.in_flight() == 0 && now == last {
            calm + 1
        } else {
            0
        };
        last = now;
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(calm, 3, "{w}x{h}: the still never rested");
    let p = app.paint(&mut st, w, h);
    st.r.render(&p).unwrap();
    let first = st.r.read_rgba().unwrap();
    for extra in [60, 120] {
        frame(&mut app, &mut st, w, h, extra);
        let p = app.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let later = st.r.read_rgba().unwrap();
        let n = later.2.iter().zip(&first.2).filter(|(a, b)| a != b).count();
        assert_eq!(n, 0, "{w}x{h}: {n} bytes drift after {extra} more frames");
    }
    first
}

#[test]
fn two_renders_of_the_now_playing_still_are_identical() {
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let (fw, fh, a) = now_playing_pixels(w, h);
        let (_, _, b) = now_playing_pixels(w, h);
        let mut rows = std::collections::BTreeSet::new();
        let mut cols = std::collections::BTreeSet::new();
        let mut count = 0;
        for (i, (x, y)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
            if x != y {
                count += 1;
                rows.insert(i as u32 / fw);
                cols.insert(i as u32 % fw);
            }
        }
        assert!(
            count == 0,
            "{w}x{h} ({fw}x{fh}): {count} pixels differ, rows {:?}..{:?}, cols {:?}..{:?}",
            rows.first(),
            rows.last(),
            cols.first(),
            cols.last()
        );
    }
}

#[test]
fn the_info_panel_has_no_overlap_or_clipping_at_every_size() {
    for (w, h) in SIZES {
        let (mut app, mut st) = start(w, h);
        open_with_i(&mut app, &mut st, w, h);
        frame(&mut app, &mut st, w, h, 12);
        let p = app.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        let rects: Vec<Rect> = p.panel_rects().into_iter().filter(|r| r.w > 14.0).collect();
        let mut found = violations(&boxes, w, h, h);
        found.extend(rect_violations(&boxes, &rects, w, h, h));
        assert!(found.is_empty(), "{w}x{h}: {found:?}");
        let panel = app.player_hits.menu_rect.expect("the panel is painted");
        let lay = tv_app::layout::Layout::new(w, h, 0);
        assert!(
            panel.h <= lay.full.h * 0.6 + 1.0,
            "{w}x{h}: panel {} is taller than 60 percent of {}",
            panel.h,
            lay.full.h
        );
        assert!(panel.x >= -1.0 && panel.right() <= lay.w + 1.0, "{w}x{h}");
        assert!(panel.y >= lay.full.y - 1.0, "{w}x{h}: panel leaves the top");
    }
}

#[test]
fn every_value_is_whole_or_ellipsised_with_the_full_text_in_the_footer() {
    for (w, h) in SIZES {
        let (mut app, mut st) = start(w, h);
        open_with_i(&mut app, &mut st, w, h);
        let rows = tv_app::info_panel::flat_rows(app.controls.info.as_ref().unwrap());
        assert!(rows.len() >= 20, "{} rows", rows.len());
        let mut truncated_without_footer = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            fill_awkward(&mut app);
            app.controls.overlay.focus = Focus::Menu(Menu::Stats, i);
            frame(&mut app, &mut st, w, h, 2);
            let p = app.paint(&mut st, w, h);
            let cut = st.r.truncated_texts(&p);
            let footer = format!("{} {}", row.label, row.value).trim().to_string();
            let texts: Vec<String> = p.text_runs().iter().map(|t| t.replace('\n', " ")).collect();
            for c in &cut {
                if *c == row.value && !texts.contains(&footer) {
                    truncated_without_footer.push(format!("{w}x{h} row {i}: {c}"));
                }
            }
        }
        assert!(
            truncated_without_footer.is_empty(),
            "{truncated_without_footer:?}"
        );
    }
}

#[test]
fn eight_reasons_are_all_listed_in_plain_words() {
    let (w, h) = (1920.0, 1080.0);
    let (mut app, mut st) = start(w, h);
    open_with_i(&mut app, &mut st, w, h);
    let info = app.controls.info.as_ref().unwrap();
    let text = info.all_text();
    for words in [
        "container not supported by this box",
        "video codec not supported by this box",
        "audio codec not supported by this box",
        "audio channels not supported by this box",
        "subtitle codec not supported by this box",
        "bitrate is above the quality limit",
        "direct play failed on this box",
        "the audio stream could not be read",
    ] {
        assert!(text.contains(words), "{words} missing from {text}");
    }
}

#[test]
fn the_info_key_the_i_key_and_the_chip_open_the_panel_and_back_closes_it() {
    let (w, h) = (1920.0, 1080.0);
    let (mut app, mut st) = start(w, h);
    for key in [KeyName::Info, KeyName::Char('i')] {
        press_info_key(&mut app, key);
        frame(&mut app, &mut st, w, h, 2);
        assert!(matches!(
            app.controls.overlay.focus,
            Focus::Menu(Menu::Stats, _)
        ));
        app.press(Key::Back);
        frame(&mut app, &mut st, w, h, 2);
        assert_eq!(app.controls.overlay.focus, Focus::Hidden);
        press_info_key(&mut app, key);
        press_info_key(&mut app, key);
        frame(&mut app, &mut st, w, h, 2);
        assert!(
            matches!(app.controls.overlay.focus, Focus::Bar(_)),
            "the key toggles the panel closed"
        );
        app.press(Key::Back);
        frame(&mut app, &mut st, w, h, 2);
    }
    app.press(Key::Up);
    let chips = tv_app::controls::chips_for(app.playback.session.as_ref().unwrap());
    let at = chips.iter().position(|c| *c == Chip::Info).unwrap();
    app.controls.overlay.focus = Focus::Bar(at);
    app.press(Key::Select);
    frame(&mut app, &mut st, w, h, 2);
    if !matches!(app.controls.overlay.focus, Focus::Menu(Menu::Stats, _)) {
        app.press(Key::Up);
        app.press(Key::Right);
        app.press(Key::Down);
        frame(&mut app, &mut st, w, h, 2);
    }
    assert!(matches!(
        app.controls.overlay.focus,
        Focus::Menu(Menu::Stats, _)
    ));
    app.press(Key::Back);
    assert_eq!(app.controls.overlay.focus, Focus::Hidden);
}

#[test]
fn the_audio_section_says_why_surround_passthrough_was_refused() {
    let (w, h) = (1920.0, 1080.0);
    let (mut app, mut st) = start(w, h);
    open_with_i(&mut app, &mut st, w, h);
    let info = app.controls.info.as_ref().unwrap();
    assert_eq!(info.value_in("Audio", "Surround passthrough"), None);
    let fake = app.playback.fake.as_ref().unwrap().clone();
    fake.lock().unwrap().bitstream_refusal = Some("the sink takes no TrueHD".into());
    app.controls.info_age = f32::MAX;
    frame(&mut app, &mut st, w, h, 3);
    let info = app.controls.info.as_ref().unwrap();
    assert_eq!(
        info.value_in("Audio", "Surround passthrough"),
        Some("Surround passthrough refused: The sink takes no TrueHD")
    );
}

#[test]
fn the_panel_refreshes_once_a_second_while_open() {
    let (w, h) = (1920.0, 1080.0);
    let (mut app, mut st) = start(w, h);
    open_with_i(&mut app, &mut st, w, h);
    let first = app.controls.info.clone().unwrap();
    app.playback
        .fake
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .reading
        .dropped_frames = Some(99);
    app.settle(0.5);
    assert_eq!(app.controls.info.as_ref().unwrap(), &first);
    app.settle(0.7);
    let later = app.controls.info.as_ref().unwrap();
    assert_eq!(
        later.value_in("Video", "Frames"),
        Some("99 dropped, 340 late")
    );
}

#[test]
fn nothing_secret_is_painted_anywhere_in_the_panel() {
    let (w, h) = (1920.0, 1080.0);
    let (mut app, mut st) = start(w, h);
    open_with_i(&mut app, &mut st, w, h);
    frame(&mut app, &mut st, w, h, 6);
    let p = app.paint(&mut st, w, h);
    let all = p.text_runs().join("\n");
    for needle in [
        "api_key", "ApiKey", "Token", "token", "X-Emby", "password", "?",
    ] {
        assert!(!all.contains(needle), "{needle} found in painted text");
    }
}
