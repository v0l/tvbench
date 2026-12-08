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
fn the_app_decides_the_output_when_ticked_without_a_decision() {
    let dir = tempfile::tempdir().unwrap();
    let Some(mut lp) = build(&dir.path().join("f")) else {
        return;
    };
    let out = lp.tick(0.016).unwrap();
    assert!(matches!(out, PresentOutcome::Presented { hdr: false, .. }));
}
