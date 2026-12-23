use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::direct_display::{
    DirectDisplay, FakeDevice, FakeHotplug, FakeSeat, HotplugEvent, SeatEvent,
};
use tv_app::direct_run::{DirectLoop, OffscreenTarget};
use tv_app::display_backend::{OutputMode, PixelFormat, PresentOutcome};
use tv_app::stage::Stage;
use tv_app::updates::FirstFrame;
use tv_core::hdr::{HdrDecision, HdrLink, SdrReason};

const PQ: HdrDecision = HdrDecision::Pq {
    link: HdrLink::Rgb10,
};
const SDR: HdrDecision = HdrDecision::Sdr(SdrReason::ContentIsSdr);

type Loop = DirectLoop<FakeSeat, FakeHotplug, FakeDevice, OffscreenTarget>;

fn gpu() -> Option<Arc<Gpu>> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::VULKAN;
    Gpu::with_instance(wgpu::Instance::new(desc), None)
        .ok()
        .map(Arc::new)
}

fn build(frame_path: &std::path::Path) -> Option<Loop> {
    let gpu = gpu()?;
    let stage = Stage::with_gpu(gpu.clone()).unwrap();
    let display = DirectDisplay::open(
        FakeSeat::default(),
        FakeHotplug::default(),
        FakeDevice::vc4_hdmi_4k30(),
        "/dev/dri/card0",
    )
    .unwrap();
    Some(DirectLoop::new(
        App::new(),
        stage,
        display,
        OffscreenTarget::new(gpu),
        FirstFrame::new(Some(frame_path.to_path_buf())),
    ))
}

fn hd() -> OutputMode {
    OutputMode {
        width: 1920,
        height: 1080,
        refresh_mhz: 60_000,
        pixel_clock_khz: 148_500,
    }
}

#[test]
fn first_frame_is_presented_and_marked() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("first-frame");
    let Some(mut lp) = build(&marker) else { return };
    assert!(!marker.exists());
    let out = lp.tick_with(SDR, None, 0.016).unwrap();
    assert!(matches!(
        out,
        PresentOutcome::Presented {
            hdr: false,
            format: PixelFormat::Bgra8
        }
    ));
    assert_eq!(lp.frames, 1);
    assert_eq!(lp.target.presented, 1);
    assert_eq!(lp.target.configured[0].0, (3840, 2160));
    assert!(marker.exists());
}

#[test]
fn hdr_content_configures_a_ten_bit_pq_surface() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    let out = lp.tick_with(PQ, None, 0.016).unwrap();
    assert!(matches!(out, PresentOutcome::Presented { hdr: true, .. }));
    let (_, plan) = lp.target.configured.last().unwrap();
    assert_eq!(plan.format, wgpu::TextureFormat::Rgb10a2Unorm);
    assert_eq!(plan.color_space, wgpu::SurfaceColorSpace::Bt2100Pq);
}

#[test]
fn hotplug_renegotiates_the_mode_and_resizes_the_surface() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    lp.tick_with(SDR, None, 0.016).unwrap();
    lp.display.device_mut().mode = Some(hd());
    lp.display
        .hotplug_mut()
        .queued
        .push(HotplugEvent::ConnectorChanged);
    lp.tick_with(SDR, None, 0.016).unwrap();
    assert_eq!(lp.target.configured.len(), 2);
    assert_eq!(lp.target.configured[1].0, (1920, 1080));
    assert_eq!(lp.frames, 2);
}

#[test]
fn a_relinked_device_with_another_mode_resizes_the_surface_and_keeps_presenting() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    lp.tick_with(SDR, None, 0.016).unwrap();
    let mut fresh = FakeDevice::vc4_hdmi_4k30();
    fresh.mode = Some(hd());
    lp.relinked(fresh);
    lp.tick_with(SDR, None, 0.016).unwrap();
    assert_eq!(lp.target.configured.last().unwrap().0, (1920, 1080));
    assert_eq!(lp.frames, 2);
}

#[test]
fn unplugging_the_display_stops_presenting() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    lp.tick_with(SDR, None, 0.016).unwrap();
    lp.display.device_mut().mode = None;
    lp.display
        .hotplug_mut()
        .queued
        .push(HotplugEvent::ConnectorChanged);
    let out = lp.tick_with(SDR, None, 0.016).unwrap();
    assert_eq!(out, PresentOutcome::NoDisplay);
    assert_eq!(lp.frames, 1);
}

#[test]
fn seat_disable_stops_presenting_and_enable_resumes() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    lp.tick_with(SDR, None, 0.016).unwrap();
    lp.display.seat_mut().queued.push(SeatEvent::Disabled);
    assert_eq!(
        lp.tick_with(SDR, None, 0.016).unwrap(),
        PresentOutcome::Paused
    );
    assert_eq!(
        lp.tick_with(SDR, None, 0.016).unwrap(),
        PresentOutcome::Paused
    );
    assert_eq!(lp.frames, 1);
    lp.display.seat_mut().queued.push(SeatEvent::Enabled);
    let out = lp.tick_with(SDR, None, 0.016).unwrap();
    assert!(matches!(out, PresentOutcome::Presented { .. }));
    assert_eq!(lp.frames, 2);
}

#[test]
fn a_connector_that_refuses_hdr_falls_back_to_an_sdr_surface_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    lp.display.device_mut().connector.fail_writes = true;
    let out = lp.tick_with(PQ, None, 0.016).unwrap();
    match out {
        PresentOutcome::HdrFallback { reason, format } => {
            assert!(!reason.is_empty());
            assert_eq!(format, PixelFormat::Bgra8);
        }
        other => panic!("{other:?}"),
    }
    let (_, plan) = lp.target.configured.last().unwrap();
    assert_eq!(plan.format, wgpu::TextureFormat::Bgra8Unorm);
    assert_eq!(lp.frames, 1);
}

#[test]
fn a_surface_without_pq_never_asks_the_connector_for_hdr() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    lp.target.supports_pq = false;
    let out = lp.tick_with(PQ, None, 0.016).unwrap();
    assert!(matches!(out, PresentOutcome::Presented { hdr: false, .. }));
    assert!(
        !lp.display
            .device()
            .log
            .iter()
            .any(|l| l.contains("Colorspace=9"))
    );
}

#[test]
fn a_direct_run_playing_a_fake_source_writes_the_metrics_line() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    lp.app.wait_loaded();
    lp.app.use_fake_player();
    lp.tick_with(SDR, None, 0.016).unwrap();
    assert_eq!(lp.last_metrics_line, None, "menus log no metrics");
    lp.app
        .start_playback_for_scene(tv_core::media::MediaId::new("demo", "movie-4"));
    lp.app.wait_loaded();
    lp.app.set_video_live(true);
    lp.app
        .fake_event(lumina_video_core::player_api::PlayerEvent::Duration(600.0));
    lp.app
        .fake_event(lumina_video_core::player_api::PlayerEvent::Position(2.0));
    lp.tick_with(SDR, None, 0.016).unwrap();
    let line = lp.last_metrics_line.clone().expect("a metrics line");
    assert!(line.starts_with("metrics pos"), "{line}");
}

#[test]
fn twenty_five_fps_video_switches_the_tv_to_fifty_hz_and_stopping_restores_it() {
    use tv_core::refresh::Mode;
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    let desktop = Mode {
        width: 2560,
        height: 1440,
        refresh_mhz: 59_951,
    };
    let fifty = Mode {
        width: 1920,
        height: 1080,
        refresh_mhz: 50_000,
    };
    lp.target.desktop = Some(desktop);
    lp.target.modes = vec![
        desktop,
        Mode {
            width: 1920,
            height: 1080,
            refresh_mhz: 60_000,
        },
        fifty,
    ];
    lp.app.wait_loaded();
    lp.app.use_fake_player();
    lp.app
        .playback
        .fake
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .counters
        .src_fps = Some(25.0);
    lp.tick_with(SDR, None, 0.016).unwrap();
    assert_eq!(lp.target.current, None, "the menus keep the desktop mode");
    lp.app
        .start_playback_for_scene(tv_core::media::MediaId::new("demo", "movie-4"));
    lp.app.wait_loaded();
    lp.app.set_video_live(true);
    lp.app
        .fake_event(lumina_video_core::player_api::PlayerEvent::Duration(600.0));
    lp.app
        .fake_event(lumina_video_core::player_api::PlayerEvent::Position(2.0));
    for _ in 0..4 {
        lp.tick_with(SDR, None, 0.016).unwrap();
    }
    if let Some(info) = lp
        .app
        .playback
        .session
        .as_mut()
        .and_then(|s| s.stream_info.as_mut())
    {
        info.frame_rate = Some(25.0);
    }
    lp.tick_with(SDR, None, 0.016).unwrap();
    assert_eq!(
        lp.app.refresh_want(),
        tv_core::refresh::Want::Content(tv_core::refresh::Content {
            fps: 25.0,
            height: 1080
        })
    );
    assert_eq!(lp.target.current, Some(fifty));
    assert_eq!(lp.target.configured.last().unwrap().0, (1920, 1080));
    assert_eq!(lp.app.env.ladder.interval_ms().round(), 20.0);
    lp.app.playback.stop(&lp.app.env.data.clone());
    lp.tick_with(SDR, None, 0.016).unwrap();
    assert_eq!(lp.target.current, Some(desktop));
    assert_eq!(lp.target.configured.last().unwrap().0, (2560, 1440));
}

#[test]
fn match_refresh_off_never_changes_the_mode() {
    use tv_core::refresh::Mode;
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    let desktop = Mode {
        width: 1920,
        height: 1080,
        refresh_mhz: 60_000,
    };
    lp.target.desktop = Some(desktop);
    lp.target.modes = vec![
        desktop,
        Mode {
            width: 1920,
            height: 1080,
            refresh_mhz: 50_000,
        },
    ];
    lp.app.env.settings.refresh_match = tv_core::refresh::Match::Off;
    lp.app.wait_loaded();
    lp.app.use_fake_player();
    lp.app
        .playback
        .fake
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .counters
        .src_fps = Some(25.0);
    lp.app
        .start_playback_for_scene(tv_core::media::MediaId::new("demo", "movie-4"));
    lp.app.set_video_live(true);
    lp.app
        .fake_event(lumina_video_core::player_api::PlayerEvent::Duration(600.0));
    lp.app
        .fake_event(lumina_video_core::player_api::PlayerEvent::Position(2.0));
    for _ in 0..4 {
        lp.tick_with(SDR, None, 0.016).unwrap();
    }
    if let Some(info) = lp
        .app
        .playback
        .session
        .as_mut()
        .and_then(|s| s.stream_info.as_mut())
    {
        info.frame_rate = Some(25.0);
    }
    lp.tick_with(SDR, None, 0.016).unwrap();
    assert!(matches!(
        lp.app.refresh_want(),
        tv_core::refresh::Want::Content(_)
    ));
    assert_eq!(lp.target.current, None);
}

#[test]
fn an_idle_direct_loop_renders_no_frames() {
    for (reduced, quality) in [
        (true, None),
        (false, Some(glass_bench_render::Quality::Low)),
    ] {
        idle_renders_nothing(reduced, quality);
    }
}

fn idle_renders_nothing(reduced: bool, quality: Option<glass_bench_render::Quality>) {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    lp.app.wait_loaded();
    lp.app.env.settings.reduced = reduced;
    lp.app.env.settings.quality = quality;
    lp.display.device_mut().mode = Some(hd());
    lp.display
        .hotplug_mut()
        .queued
        .push(HotplugEvent::ConnectorChanged);
    for _ in 0..60 {
        lp.tick_with(SDR, None, 1.0 / 60.0).unwrap();
    }
    let settled = lp.frames;
    for _ in 0..30 {
        lp.tick_with(SDR, None, 1.0 / 60.0).unwrap();
    }
    assert_eq!(lp.frames, settled, "reduced {reduced} quality {quality:?}");
    lp.redraw_unchanged = true;
    lp.tick_with(SDR, None, 1.0 / 60.0).unwrap();
    assert_eq!(lp.frames, settled + 1);
    lp.redraw_unchanged = false;
    let settled = lp.frames;
    for down in [true, false] {
        lp.app.input(glass_bench_core::input::Event::Key {
            key: glass_bench_core::input::KeyName::Right,
            down,
            mods: glass_bench_core::input::Mods::default(),
            repeat: false,
        });
    }
    for _ in 0..30 {
        lp.tick_with(SDR, None, 1.0 / 60.0).unwrap();
    }
    assert!(lp.frames > settled);
}

#[test]
fn the_drifting_home_screen_redraws_on_the_idle_wake_and_not_at_frame_rate() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    lp.app.wait_loaded();
    lp.app.env.settings.reduced = false;
    lp.display.device_mut().mode = Some(hd());
    lp.display
        .hotplug_mut()
        .queued
        .push(HotplugEvent::ConnectorChanged);
    let idle = tv_app::wake::IDLE_WAKE.as_secs_f32();
    for _ in 0..(tv_app::wake::INPUT_ACTIVE_SECS / idle) as usize + 8 {
        lp.tick_with(SDR, None, idle).unwrap();
    }
    assert!(!lp.app.wake_sources(0, false).any());
    let settled = lp.frames;
    lp.tick_with(SDR, None, idle).unwrap();
    assert_eq!(lp.frames, settled + 1, "the backdrop is still drifting");
}

#[test]
fn the_app_decides_the_output_when_ticked_without_a_decision() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    let out = lp.tick(0.016).unwrap();
    assert!(matches!(out, PresentOutcome::Presented { hdr: false, .. }));
}
