use std::time::Duration;

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use tv_core::colour::ColourInfo;

pub fn colour_from_structure(s: &gst::StructureRef) -> Option<ColourInfo> {
    let colorimetry = s.get::<String>("colorimetry").ok();
    let mastering = s.get::<String>("mastering-display-info").ok();
    let light = s.get::<String>("content-light-level").ok();
    ColourInfo::from_caps(
        colorimetry.as_deref(),
        mastering.as_deref(),
        light.as_deref(),
    )
}

pub fn probe(url: &str, timeout: Duration) -> Option<ColourInfo> {
    gst::init().ok()?;
    let pipeline = gst::Pipeline::new();
    let source = gst::ElementFactory::make("uridecodebin")
        .property("uri", url)
        .build()
        .ok()?;
    let convert = gst::ElementFactory::make("videoconvert").build().ok()?;
    let sink = gst_app::AppSink::builder()
        .caps(
            &gstreamer_video::VideoCapsBuilder::new()
                .format(gstreamer_video::VideoFormat::Nv12)
                .build(),
        )
        .max_buffers(1)
        .drop(true)
        .build();
    pipeline
        .add_many([&source, &convert, sink.upcast_ref()])
        .ok()?;
    convert.link(&sink).ok()?;
    let convert_weak = convert.downgrade();
    source.connect_pad_added(move |_, pad| {
        let Some(convert) = convert_weak.upgrade() else {
            return;
        };
        let is_video = pad
            .current_caps()
            .or_else(|| Some(pad.query_caps(None)))
            .and_then(|c| c.structure(0).map(|s| s.name().starts_with("video/")))
            .unwrap_or(false);
        if is_video && let Some(sink_pad) = convert.static_pad("sink") {
            let _ = pad.link(&sink_pad);
        }
    });
    pipeline.set_state(gst::State::Paused).ok()?;
    let sample = sink.try_pull_preroll(gst::ClockTime::from_nseconds(timeout.as_nanos() as u64));
    let colour = sample
        .as_ref()
        .and_then(|s| s.caps())
        .and_then(|c| c.structure(0))
        .and_then(colour_from_structure);
    let _ = pipeline.set_state(gst::State::Null);
    colour
}
