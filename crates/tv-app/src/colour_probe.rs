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

pub fn probe_rpu(url: &str, timeout: Duration) -> Option<glass_bench_render::dovi::DoviParams> {
    gst::init().ok()?;
    let pipeline = gst::Pipeline::new();
    let source = gst::ElementFactory::make("uridecodebin")
        .property("uri", url)
        .property("caps", gst::Caps::builder("video/x-h265").build())
        .build()
        .ok()?;
    let parse = gst::ElementFactory::make("h265parse").build().ok()?;
    let sink = gst_app::AppSink::builder()
        .caps(
            &gst::Caps::builder("video/x-h265")
                .field("stream-format", "byte-stream")
                .field("alignment", "au")
                .build(),
        )
        .max_buffers(8)
        .drop(false)
        .sync(false)
        .build();
    pipeline
        .add_many([&source, &parse, sink.upcast_ref()])
        .ok()?;
    parse.link(&sink).ok()?;
    let parse_weak = parse.downgrade();
    source.connect_pad_added(move |_, pad| {
        let Some(parse) = parse_weak.upgrade() else {
            return;
        };
        if let Some(sink_pad) = parse.static_pad("sink")
            && !sink_pad.is_linked()
        {
            let _ = pad.link(&sink_pad);
        }
    });
    pipeline.set_state(gst::State::Playing).ok()?;
    let deadline = std::time::Instant::now() + timeout;
    let mut found = None;
    while found.is_none() && std::time::Instant::now() < deadline {
        let wait = gst::ClockTime::from_mseconds(500);
        let Some(sample) = sink.try_pull_sample(wait) else {
            if sink.is_eos() {
                break;
            }
            continue;
        };
        let Some(buffer) = sample.buffer() else {
            continue;
        };
        let Ok(map) = buffer.map_readable() else {
            continue;
        };
        found = glass_bench_render::dovi::find_rpu_nals(map.as_slice())
            .iter()
            .find_map(|nal| glass_bench_render::dovi::DoviParams::from_nal(nal).ok());
    }
    let _ = pipeline.set_state(gst::State::Null);
    found
}

pub fn probe(url: &str, timeout: Duration) -> Option<ColourInfo> {
    probe_with_caps(url, timeout).0
}

pub fn probe_with_caps(
    url: &str,
    timeout: Duration,
) -> (Option<ColourInfo>, Option<tv_core::scan::Interlace>) {
    probe_inner(url, timeout).unwrap_or((None, None))
}

fn probe_inner(
    url: &str,
    timeout: Duration,
) -> Option<(Option<ColourInfo>, Option<tv_core::scan::Interlace>)> {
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
    let structure = sample.as_ref().and_then(|s| s.caps()).and_then(|c| c.structure(0));
    let colour = structure.and_then(colour_from_structure);
    let interlace = structure.and_then(crate::scan_probe::decoded_interlace);
    let _ = pipeline.set_state(gst::State::Null);
    Some((colour, interlace))
}
