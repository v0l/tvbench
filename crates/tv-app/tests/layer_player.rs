use std::sync::Arc;

use glass_bench_render::Gpu;
use hwmedia::fake::{FakeBackend, Script};
use hwmedia::{
    Capabilities, ClockOwner, Codec, CodecCaps, Direction, Implementation, Media, OutputModes,
    PresentCaps, PresentTargetKind,
};
use lumina_video_core::player_api::{Aspect, video_rect};
use lumina_video_core::player_builder::PresentedLayer;
use tv_app::app::App;
use tv_app::stage::Stage;

const CLIP_SIZE: (u32, u32) = (1280, 720);

fn clip() -> String {
    format!("{}/tests/data/bench_clip.mp4", env!("CARGO_MANIFEST_DIR"))
}

fn tv_layer(screen: (u32, u32)) -> PresentedLayer {
    let mut caps = Capabilities::empty("fake tv");
    let mut v = CodecCaps::new(
        Media::Video,
        Direction::Decode,
        Codec::H264,
        Implementation::Hardware,
    );
    v.max_width = 3840;
    v.max_height = 2160;
    v.max_instances = 2;
    v.output = OutputModes::present_only(PresentCaps {
        targets: vec![PresentTargetKind::Layer],
        clocks: vec![ClockOwner::Platform],
    });
    caps.entries.push(v);
    PresentedLayer::new(FakeBackend::shared(Script::new(caps)), screen)
        .with_window("window-1")
        .with_audio_output(Arc::new(|decoder, handle| {
            Ok(lumina_video_core::packet_audio::PacketAudio::open_null(
                decoder, handle, 1.0,
            ))
        }))
}

fn idle_app(st: &mut Stage, gpu: &Arc<Gpu>, size: (u32, u32)) -> App {
    let mut app = App::stress();
    app.wait_loaded();
    app.use_lumina_layered(gpu.clone(), st, Some(tv_layer(size)), None);
    app
}

fn live_app(st: &mut Stage, gpu: &Arc<Gpu>, size: (u32, u32)) -> App {
    let mut app = idle_app(st, gpu, size);
    let _ = app.paint(st, size.0 as f32, size.1 as f32);
    app.play_url(&clip(), "Clip", 0);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.video_hole().is_none() || app.play_stats().is_none_or(|s| s.presented.is_none()) {
        assert!(
            std::time::Instant::now() < until,
            "the layer player never showed a picture: phase {:?}, failure {:?}, toast {:?}",
            app.playback_phase(),
            app.playback.last_failure(),
            app.toast_text()
        );
        app.settle(0.05);
        let _ = app.paint(st, size.0 as f32, size.1 as f32);
        std::thread::yield_now();
    }
    app
}

fn alpha_at(rgba: &[u8], w: u32, x: u32, y: u32) -> u8 {
    rgba[((y * w + x) * 4 + 3) as usize]
}

#[test]
fn the_one_player_takes_the_layer_route_when_the_backend_shows_video_itself() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let app = idle_app(&mut st, &gpu, (1920, 1080));
    assert!(app.presented_mode());

    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut plain = App::stress();
    plain.wait_loaded();
    plain.use_lumina_layered(gpu.clone(), &mut st, None, None);
    assert!(!plain.presented_mode());
    assert_eq!(plain.video_hole(), None);
}

#[test]
fn the_hole_is_transparent_and_matches_the_video_rect_at_every_size() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    for size in [(3840u32, 2160u32), (1920, 1080), (390, 844)] {
        let mut st = Stage::with_gpu(gpu.clone()).unwrap();
        let mut app = live_app(&mut st, &gpu, size);
        let hole = app.video_hole().expect("a hole while the picture plays");
        let want = video_rect(Some(CLIP_SIZE), size, Aspect::Fit);
        assert_eq!(
            (hole.x, hole.y, hole.w, hole.h),
            (
                want.x as f32,
                want.y as f32,
                want.width as f32,
                want.height as f32
            ),
            "{size:?}"
        );
        app.controls.overlay.focus = tv_app::overlay::Focus::Bar(0);
        let p = app.paint(&mut st, size.0 as f32, size.1 as f32);
        st.r.render(&p).unwrap();
        let (w, _h, rgba) = st.r.read_rgba().unwrap();
        let cx = (want.x as u32 + want.width / 2).min(w - 1);
        let cy = want.y as u32 + want.height / 2;
        assert_eq!(
            alpha_at(&rgba, w, cx, cy),
            0,
            "{size:?} centre of the video is not a hole"
        );
        if want.y > 4 {
            assert_eq!(alpha_at(&rgba, w, cx, 1), 255, "{size:?} bars are opaque");
        }
    }
}

#[test]
fn the_debug_osd_toggles_and_draws_over_the_video_hole_with_live_numbers() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let size = (1920u32, 1080u32);
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut app = live_app(&mut st, &gpu, size);
    assert!(!app.debug_osd.shown);
    let stats = app.play_stats().expect("stats while the picture plays");
    assert!(
        stats.presented.is_some() && stats.feed.is_some(),
        "{stats:?}"
    );
    app.toggle_debug_osd();
    for _ in 0..5 {
        app.settle(0.1);
        app.note_frame(4.0);
    }
    let lines = app
        .debug_osd
        .lines(app.play_stats().as_ref(), "12:00")
        .join("\n");
    assert!(lines.contains("sent") && lines.contains("ui "), "{lines}");
    let p = app.paint(&mut st, size.0 as f32, size.1 as f32);
    st.r.render(&p).unwrap();
    let (w, _h, rgba) = st.r.read_rgba().unwrap();
    let n = app.debug_osd.lines(None, "").len() + 7;
    let r = tv_app::debug_osd::panel_rect(&tv_app::layout::Layout::new(1920.0, 1080.0, 0), n);
    let hole = app.video_hole().unwrap();
    let x = (r.x + r.w - 40.0) as u32;
    let y = (hole.y + 10.0).max(r.y + 30.0) as u32;
    assert!(
        alpha_at(&rgba, w, x, y) > 150,
        "osd not drawn over the hole at {x},{y}"
    );
    app.toggle_debug_osd();
    let p = app.paint(&mut st, size.0 as f32, size.1 as f32);
    st.r.render(&p).unwrap();
    let (w, _h, rgba) = st.r.read_rgba().unwrap();
    assert_eq!(
        alpha_at(&rgba, w, x, y),
        0,
        "osd still drawn after the second toggle"
    );
}

#[test]
fn the_info_panel_names_the_decoder_and_the_hole_stays_under_it() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let size = (1920u32, 1080u32);
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut app = live_app(&mut st, &gpu, size);
    app.controls.overlay.focus = tv_app::overlay::Focus::Menu(tv_app::overlay::Menu::Stats, 0);
    app.controls.info_age = f32::MAX;
    for _ in 0..6 {
        app.settle(0.1);
        let _ = app.paint(&mut st, size.0 as f32, size.1 as f32);
    }
    let info = app.controls.info.as_ref().expect("panel rows");
    let decoder = info.value_in("Video", "Decoder").unwrap();
    assert!(
        !decoder.contains("Presented") && !decoder.contains("the TV"),
        "{decoder}"
    );
    assert!(decoder.contains("hwmedia fake"), "{decoder}");
    assert!(decoder.contains("hardware"), "{decoder}");
    assert!(decoder.contains("H.264"), "{decoder}");
    assert!(decoder.contains("1280x720"), "{decoder}");
    assert_eq!(info.value_in("Video", "Playing at"), None);
    assert_eq!(info.value_in("Video", "Deinterlacer"), None);
    let hole = app
        .video_hole()
        .expect("the hole stays while the panel is open");
    assert_eq!((hole.w, hole.h), (1920.0, 1080.0));
    let p = app.paint(&mut st, size.0 as f32, size.1 as f32);
    st.r.render(&p).unwrap();
    let (w, _h, rgba) = st.r.read_rgba().unwrap();
    let panel = app.player_hits.menu_rect.expect("panel painted");
    let (px, py) = ((panel.x + 6.0) as u32, (panel.y + panel.h * 0.5) as u32);
    assert!(
        alpha_at(&rgba, w, px, py) > 0,
        "the panel is drawn over the hole"
    );
    assert_eq!(
        alpha_at(&rgba, w, 4, 4),
        0,
        "outside the panel the hole stays clear"
    );
}

#[test]
fn the_app_moves_the_hole_when_the_window_is_resized() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let mut app = live_app(&mut st, &gpu, (1920, 1080));
    for size in [(3840u32, 2160u32), (390, 844)] {
        for _ in 0..3 {
            app.settle(0.1);
            let _ = app.paint(&mut st, size.0 as f32, size.1 as f32);
        }
        let want = video_rect(Some(CLIP_SIZE), size, Aspect::Fit);
        let hole = app.video_hole().unwrap();
        assert_eq!(
            (hole.x, hole.y, hole.w, hole.h),
            (
                want.x as f32,
                want.y as f32,
                want.width as f32,
                want.height as f32
            ),
            "{size:?}"
        );
    }
}

#[test]
fn the_hole_is_gone_when_nothing_plays() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let app = idle_app(&mut st, &gpu, (1920, 1080));
    assert_eq!(app.video_hole(), None);
}

#[test]
fn the_playback_options_come_from_the_same_layer_the_player_plays_on() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu.clone()).unwrap();
    let app = idle_app(&mut st, &gpu, (1920, 1080));
    let rows = app.playback_option_rows_for_url(&clip()).unwrap();
    let text = format!("{rows:?}");
    assert!(
        text.contains(lumina_video_core::player_builder::PRESENTED_ROUTE),
        "{text}"
    );
    assert!(text.contains("H.264"), "{text}");
}
