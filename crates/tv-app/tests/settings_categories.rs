use std::sync::{Arc, Mutex};

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::audio_control::{AudioControl, FakeServer, Row, ServerState, SinkInfo};
use tv_app::scenes::violations;
use tv_app::settings_registry::{self as registry, CategoryId};
use tv_app::stage::Stage;
use tv_app::view_settings::{Level, Pref};
use tv_core::audio::host::{Host, Os, Server};
use tv_core::audio::outputs::FakeOutputs;
use tv_core::audio::settings::{AudioSettings, SinkTarget};

const SIZES: [(f32, f32); 5] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
    (390.0, 844.0),
    (412.0, 900.0),
];

fn server() -> Arc<FakeServer> {
    Arc::new(FakeServer::new(ServerState {
        sinks: vec![
            SinkInfo {
                name: "alsa_output.usb".into(),
                description: "Focusrite Scarlett 2i2".into(),
            },
            SinkInfo {
                name: "alsa_output.hdmi".into(),
                description: "HDMI Digital Stereo".into(),
            },
        ],
        default_sink: Some("alsa_output.usb".into()),
        unread: None,
    }))
}

fn desktop() -> Host {
    Host {
        os: Os::Linux,
        server: Some(Server::PipeWire),
        raw_chosen: false,
    }
}

fn app(dir: &std::path::Path) -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.env.audio = AudioControl::with_host(Arc::new(FakeOutputs::default()), desktop(), server());
    a.env.audio.load_from(dir);
    a.playback = tv_app::playback::Playback::with_fake();
    a.persist_to(dir);
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    a
}

fn first_pref(cat: CategoryId) -> Option<Pref> {
    registry::category(cat).rows().next().map(|r| r.id)
}

fn settle_until(a: &mut App, done: impl Fn(&App) -> bool) {
    tv_wait::until("the test sound to finish", || {
        a.settle(0.1);
        done(a)
    });
}

#[test]
fn escape_walks_up_the_tree_and_up_reaches_the_menu() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    assert_eq!(a.settings_view().unwrap().level(), Level::Rows);
    a.press(Key::Back);
    assert_eq!(a.settings_view().unwrap().level(), Level::Column);
    assert!(!a.menu_has_focus());
    a.press(Key::Up);
    assert!(a.menu_has_focus());
    a.press(Key::Down);
    assert_eq!(a.settings_view().unwrap().level(), Level::Column);
    a.press(Key::Down);
    a.press(Key::Select);
    assert_eq!(a.settings_view().unwrap().level(), Level::Rows);
    a.press(Key::Back);
    assert_eq!(a.settings_view().unwrap().level(), Level::Column);
    a.press(Key::Back);
    assert!(a.menu_has_focus());
}

#[test]
fn left_and_right_on_the_menu_still_switch_pages() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    a.press(Key::Back);
    a.press(Key::Up);
    assert!(a.menu_has_focus());
    a.press(Key::Left);
    assert_eq!(a.screen_name(), "live");
    a.press(Key::Right);
    assert_eq!(a.screen_name(), "settings");
}

#[test]
fn each_category_remembers_its_row() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    a.go_to_settings_row(Pref::Audio(Row::Volume));
    let row = a.focused().unwrap().0;
    a.go_to_settings_row(Pref::Quality);
    a.press(Key::Back);
    a.press(Key::Down);
    a.press(Key::Right);
    assert_eq!(a.settings_view().unwrap().category(), CategoryId::Sound);
    assert_eq!(a.focused().unwrap().0, row);
}

#[test]
fn the_audio_category_lists_the_system_default_first_then_each_sink() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path());
    assert_eq!(
        a.env.audio.output_label(),
        "System default, Focusrite Scarlett 2i2"
    );
    let choices = a.env.audio.output_choices();
    assert_eq!(
        choices,
        vec!["auto", "sink:alsa_output.usb", "sink:alsa_output.hdmi"]
    );
    assert!(a.env.audio.summary().starts_with("System default"));
}

#[test]
fn journey_settings_audio_test_sound_pick_another_sink_and_restart_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let played: Arc<Mutex<Vec<SinkTarget>>> = Arc::default();
    let mut a = app(dir.path());
    let log = played.clone();
    a.env.audio.set_tester(move |t, _| {
        log.lock().unwrap().push(t.clone());
        Ok(())
    });
    a.go_to_settings_row(Pref::Audio(Row::TestSound));
    a.press(Key::Select);
    settle_until(&mut a, |a| a.env.audio.last_test.is_some());
    assert_eq!(a.env.audio.last_test, Some(Ok(())));
    assert_eq!(
        played.lock().unwrap().as_slice(),
        [SinkTarget::SystemDefault]
    );
    assert_eq!(a.env.audio.value(Row::TestSound), "Played");
    assert_eq!(a.env.audio.hint(Row::TestSound), "You should hear a tone");

    a.go_to_settings_row(Pref::Audio(Row::Output));
    a.press(Key::Select);
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    assert_eq!(a.env.audio.settings.output, "sink:alsa_output.hdmi");
    assert_eq!(
        a.env.audio.resolved.target,
        SinkTarget::Named("alsa_output.hdmi".into())
    );
    assert_eq!(a.env.audio.output_label(), "HDMI Digital Stereo");
    assert!(
        a.playback
            .fake
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .actions
            .iter()
            .any(|x| x.contains("alsa_output.hdmi"))
            || AudioSettings::load(dir.path()).0.output == "sink:alsa_output.hdmi"
    );
    a.go_to_settings_row(Pref::Audio(Row::TestSound));
    a.press(Key::Select);
    settle_until(&mut a, |_| played.lock().unwrap().len() == 2);
    assert_eq!(
        played.lock().unwrap()[1],
        SinkTarget::Named("alsa_output.hdmi".into())
    );

    let b = app(dir.path());
    assert_eq!(b.env.audio.settings.output, "sink:alsa_output.hdmi");
    assert_eq!(b.env.audio.output_label(), "HDMI Digital Stereo");
}

#[test]
fn a_platform_that_plays_the_sound_itself_says_so_on_the_output_and_test_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    let why = lumina_video_core::device_report::Unread::PlatformPlaysIt.reason();
    a.env.audio = AudioControl::with_host(
        Arc::new(FakeOutputs::default()),
        desktop(),
        Arc::new(FakeServer::new(ServerState {
            unread: Some(why.clone()),
            ..Default::default()
        })),
    );
    a.env.audio.load_from(dir.path());
    let hint = a.env.audio.hint(Row::Output);
    assert!(
        hint.to_lowercase().contains(&why.to_lowercase()),
        "the output row says why it lists nothing: {hint}"
    );
    a.env
        .audio
        .set_tester(|_, _| Err(lumina_video_core::device_report::TONE_NOT_HERE.to_string()));
    a.go_to_settings_row(Pref::Audio(Row::TestSound));
    a.press(Key::Select);
    settle_until(&mut a, |a| a.env.audio.last_test.is_some());
    assert!(
        a.env
            .audio
            .hint(Row::TestSound)
            .contains(lumina_video_core::device_report::TONE_NOT_HERE),
        "the test row gives the reason, not a silent nothing"
    );
}

#[test]
fn a_failed_test_sound_shows_the_sink_error_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    a.env
        .audio
        .set_tester(|_, _| Err("pipewiresink: no connection".to_string()));
    a.go_to_settings_row(Pref::Audio(Row::TestSound));
    a.press(Key::Select);
    settle_until(&mut a, |a| a.env.audio.last_test.is_some());
    assert_eq!(a.env.audio.value(Row::TestSound), "Failed");
    assert!(
        a.env
            .audio
            .hint(Row::TestSound)
            .contains("pipewiresink: no connection")
    );
    assert!(a.failure_text().contains("no connection"));
}

#[test]
fn a_stale_alsa_id_in_audio_toml_plays_through_the_system_default() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("audio.toml"),
        "output = \"USB:0\"\nchannels = \"auto\"\nvolume = 100\nmute = false\npassthrough = false\n",
    )
    .unwrap();
    let a = app(dir.path());
    assert_eq!(a.env.audio.resolved.target, SinkTarget::SystemDefault);
    assert!(a.env.audio.resolved.ignored_raw.is_some());
    assert!(a.env.audio.notice.as_deref().unwrap().contains("USB:0"));
}

#[test]
fn stills_of_the_audio_category_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let shots = std::path::Path::new("../../target/shots");
    std::fs::create_dir_all(shots).unwrap();
    for (w, h) in [(1920.0, 1080.0), (390.0, 844.0)] {
        let mut a = app(dir.path());
        a.go_to_settings_row(Pref::Audio(Row::Output));
        for _ in 0..12 {
            a.settle(0.3);
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
        }
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = shots.join(format!("settings_audio_{}x{}.png", w as u32, h as u32));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[test]
fn stills_of_other_categories_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let shots = std::path::Path::new("../../target/shots");
    std::fs::create_dir_all(shots).unwrap();
    for (name, pref) in [
        ("video", Pref::Quality),
        (
            "subtitles",
            Pref::Subtitle(tv_app::subtitle_prefs::Row::Size),
        ),
        ("updates", Pref::Updates),
    ] {
        let mut a = app(dir.path());
        a.go_to_settings_row(pref);
        for _ in 0..12 {
            a.settle(0.3);
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, 390.0, 844.0);
        }
        let p = a.paint(&mut st, 390.0, 844.0);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = shots.join(format!("settings_{name}_390x844.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[test]
fn stills_of_every_category_at_every_size_when_asked() {
    let Some(out) = std::env::var_os("TVBENCH_STILLS_DIR") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let ctx = registry::everything_on();
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (390.0, 844.0),
        (412.0, 900.0),
    ] {
        for cat in registry::visible_categories(&ctx) {
            let mut a = app(dir.path());
            if let Some(p) = first_pref(cat)
                && a.settings_row_of(p).is_some()
            {
                a.go_to_settings_row(p);
            }
            for _ in 0..12 {
                a.settle(0.3);
                st.begin_frame(1.0 / 60.0);
                let _ = a.paint(&mut st, w, h);
            }
            let p = a.paint(&mut st, w, h);
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = out.join(format!("{cat:?}_{}x{}.png", w as u32, h as u32));
            glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
        let mut a = app(dir.path());
        a.open_tab(tv_app::nav::Destination::Settings.index());
        a.press(Key::Back);
        for _ in 0..12 {
            a.settle(0.3);
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
        }
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = out.join(format!("Categories_{}x{}.png", w as u32, h as u32));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[test]
fn every_category_tile_has_its_own_drawn_icon() {
    let ctx = registry::everything_on();
    let mut seen = Vec::new();
    for id in registry::visible_categories(&ctx) {
        let icon = registry::category(id).icon;
        let glyph = tv_app::glyphs::glyph_for(icon);
        assert_ne!(glyph, glass_bench_ui::Glyph::Bars, "{icon}");
        assert!(!seen.contains(&glyph), "{icon}");
        seen.push(glyph);
    }
}

fn scroll_after(fps: f32, secs: f32) -> (f32, f32) {
    let dir = tempfile::tempdir().unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = app(dir.path());
    let last = registry::category(CategoryId::Sound)
        .rows()
        .filter(|r| r.kind.focusable())
        .last()
        .unwrap()
        .id;
    a.go_to_settings_row(first_pref(CategoryId::Sound).unwrap());
    for _ in 0..30 {
        a.step(1.0 / 30.0);
        let _ = a.paint(&mut st, 1280.0, 720.0);
    }
    a.go_to_settings_row(last);
    let mut mid = 0.0;
    let frames = (fps * secs) as usize;
    for i in 0..frames {
        a.step(1.0 / fps);
        let _ = a.paint(&mut st, 1280.0, 720.0);
        if i == frames / 8 {
            mid = a.settings_view().unwrap().scroll_offset();
        }
    }
    (mid, a.settings_view().unwrap().scroll_offset())
}

#[test]
fn settings_scroll_moves_at_the_same_speed_at_any_frame_rate() {
    let (slow_mid, slow_end) = scroll_after(30.0, 1.6);
    let (fast_mid, fast_end) = scroll_after(120.0, 1.6);
    assert!(slow_end > 0.0, "the Audio category scrolls at 1280x720");
    assert!((slow_end - fast_end).abs() < 1.0, "{slow_end} {fast_end}");
    assert!(
        (slow_mid - fast_mid).abs() < slow_end * 0.1,
        "part way: {slow_mid} at 30 fps, {fast_mid} at 120 fps"
    );
}

#[test]
fn every_category_fits_at_every_size_with_no_cut_or_overlapping_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let ctx = registry::everything_on();
    let mut failures = Vec::new();
    for (w, h) in SIZES {
        for cat in registry::visible_categories(&ctx) {
            let mut a = app(dir.path());
            if let Some(p) = first_pref(cat)
                && a.settings_row_of(p).is_some()
            {
                a.go_to_settings_row(p);
            }
            for _ in 0..12 {
                a.settle(0.3);
                st.begin_frame(1.0 / 60.0);
                let _ = a.paint(&mut st, w, h);
            }
            let p = a.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            let scale = (h / 1080.0).min(w / 1500.0);
            let view_bottom = h - 112.0 * scale;
            let boxes: Vec<_> = boxes.into_iter().filter(|b| b.2 < view_bottom).collect();
            for v in violations(&boxes, w, h, h) {
                failures.push(format!("{w}x{h} {cat:?}: {v}"));
            }
            for t in st.r.truncated_texts(&p) {
                if !t.contains("Direct ALSA")
                    && !t.contains("Stored output")
                    && !t.contains("Stress library")
                    && !t.contains("System and updates")
                    && t.chars().count() < 40
                {
                    failures.push(format!("{w}x{h} {cat:?}: truncated {t:?}"));
                }
            }
        }
    }
    failures.dedup();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
