use tv_core::colour::{ColourInfo, ContentLight, MasteringDisplay, VideoRange};
use tv_core::hdr::{HdrDecision, HdrLink, SdrReason};

use tv_app::direct_display::{
    DirectDisplay, FakeDevice, FakeHotplug, FakeSeat, HotplugEvent, SeatEvent,
};
use tv_app::display_backend::{DisplayBackend, PixelFormat, PresentOutcome};

fn hdr10() -> ColourInfo {
    let mut c = ColourInfo::new(VideoRange::Hdr10);
    c.mastering = Some(MasteringDisplay {
        red: (0.708, 0.292),
        green: (0.170, 0.797),
        blue: (0.131, 0.046),
        white: (0.3127, 0.3290),
        max_nits: 1000.0,
        min_nits: 0.0001,
    });
    c.light = Some(ContentLight {
        max_content_nits: 1000.0,
        max_frame_average_nits: 400.0,
    });
    c
}

const PQ: HdrDecision = HdrDecision::Pq {
    link: HdrLink::Rgb10,
};
const SDR: HdrDecision = HdrDecision::Sdr(SdrReason::ContentIsSdr);

fn display() -> DirectDisplay<FakeSeat, FakeHotplug, FakeDevice> {
    DirectDisplay::open(
        FakeSeat::default(),
        FakeHotplug::default(),
        FakeDevice::vc4_hdmi_4k30(),
        "/dev/dri/card0",
    )
    .unwrap()
}

#[test]
fn hdr_content_writes_the_connector_then_flips_a_10_bit_frame() {
    let mut d = display();
    let out = d.present(PQ, Some(&hdr10())).unwrap();
    assert_eq!(
        out,
        PresentOutcome::Presented {
            hdr: true,
            format: PixelFormat::Rgb10a2
        }
    );
    let log = &d.device().log;
    let pos = |s: &str| {
        log.iter()
            .position(|l| l == s)
            .unwrap_or_else(|| panic!("{s} in {log:?}"))
    };
    assert!(pos("max bpc=10") < pos("blob"));
    assert!(pos("blob") < pos("Colorspace=9"));
    assert!(pos("Colorspace=9") < pos("flip Rgb10a2"));
    let blob = &d.device().connector.blobs[0];
    assert_eq!(blob[4], 2);
    assert_eq!(u16::from_le_bytes([blob[26], blob[27]]), 1000);
}

#[test]
fn a_steady_stream_writes_the_connector_once() {
    let mut d = display();
    for _ in 0..5 {
        d.present(PQ, Some(&hdr10())).unwrap();
    }
    assert_eq!(d.device().connector.blobs.len(), 1);
    assert_eq!(d.device().flips.len(), 5);
}

#[test]
fn going_back_to_sdr_clears_the_metadata_and_drops_to_8_bit() {
    let mut d = display();
    d.present(PQ, Some(&hdr10())).unwrap();
    let out = d.present(SDR, None).unwrap();
    assert_eq!(
        out,
        PresentOutcome::Presented {
            hdr: false,
            format: PixelFormat::Bgra8
        }
    );
    let writes = &d.device().connector.writes;
    assert!(writes.contains(&("HDR_OUTPUT_METADATA".to_string(), 0)));
    assert!(writes.contains(&("Colorspace".to_string(), 0)));
    assert_eq!(writes.last().unwrap().0, "Colorspace");
    assert!(writes.contains(&("max bpc".to_string(), 8)));
}

#[test]
fn a_connector_that_refuses_the_write_falls_back_to_sdr_frames_and_says_why() {
    let mut d = display();
    d.device_mut().connector.fail_writes = true;
    let out = d.present(PQ, Some(&hdr10())).unwrap();
    match out {
        PresentOutcome::HdrFallback { reason, format } => {
            assert!(reason.contains("EACCES"), "{reason}");
            assert_eq!(format, PixelFormat::Bgra8);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(d.device().flips, vec![PixelFormat::Bgra8]);
}

#[test]
fn a_connector_without_hdr_properties_falls_back_without_panicking() {
    let mut dev = FakeDevice::vc4_hdmi_4k30();
    dev.connector.properties.clear();
    let mut d = DirectDisplay::open(
        FakeSeat::default(),
        FakeHotplug::default(),
        dev,
        "/dev/dri/card0",
    )
    .unwrap();
    let out = d.present(PQ, Some(&hdr10())).unwrap();
    assert!(matches!(out, PresentOutcome::HdrFallback { .. }), "{out:?}");
}

#[test]
fn losing_the_seat_pauses_and_regaining_it_rewrites_the_connector() {
    let mut d = DirectDisplay::open(
        FakeSeat::default(),
        FakeHotplug::default(),
        FakeDevice::vc4_hdmi_4k30(),
        "/dev/dri/card0",
    )
    .unwrap();
    d.present(PQ, Some(&hdr10())).unwrap();
    d.seat_mut().queued.push(SeatEvent::Disabled);
    assert_eq!(
        d.present(PQ, Some(&hdr10())).unwrap(),
        PresentOutcome::Paused
    );
    let flips = d.device().flips.len();
    d.seat_mut().queued.push(SeatEvent::Enabled);
    d.present(PQ, Some(&hdr10())).unwrap();
    assert_eq!(d.device().flips.len(), flips + 1);
    assert_eq!(d.device().connector.blobs.len(), 2);
}

#[test]
fn unplugging_the_tv_reports_no_display_and_replugging_rewrites_the_link() {
    let mut d = display();
    d.present(PQ, Some(&hdr10())).unwrap();
    let mode = d.device().mode;
    d.device_mut().mode = None;
    d.hotplug_mut().queued.push(HotplugEvent::ConnectorChanged);
    assert_eq!(
        d.present(PQ, Some(&hdr10())).unwrap(),
        PresentOutcome::NoDisplay
    );
    d.device_mut().mode = mode;
    d.hotplug_mut().queued.push(HotplugEvent::ConnectorChanged);
    d.present(PQ, Some(&hdr10())).unwrap();
    assert_eq!(d.device().connector.blobs.len(), 2);
}

#[test]
fn a_refused_seat_is_an_error_before_anything_is_opened() {
    let seat = FakeSeat {
        refuse: true,
        ..FakeSeat::default()
    };
    let r = DirectDisplay::open(
        seat,
        FakeHotplug::default(),
        FakeDevice::vc4_hdmi_4k30(),
        "/dev/dri/card0",
    );
    assert!(r.is_err());
}
