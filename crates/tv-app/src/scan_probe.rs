use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use tv_core::audio_desc::{PmtAudio, PmtFinder};
use tv_core::scan::{Interlace, ScanCodec, StreamFacts, scan_h264, scan_mpeg2};

const KEEP_BYTES: usize = 700_000;
const WANT_SPAN: Duration = Duration::from_millis(2500);
const MAX_BYTES: usize = 6_000_000;

pub struct ProbeResult {
    pub facts: StreamFacts,
    pub audio: Vec<PmtAudio>,
}

fn elementary_caps() -> gst::Caps {
    gst::Caps::builder_full()
        .structure(
            gst::Structure::builder("video/x-h264")
                .field("stream-format", "byte-stream")
                .build(),
        )
        .structure(
            gst::Structure::builder("video/mpeg")
                .field("mpegversion", 2i32)
                .field("systemstream", false)
                .build(),
        )
        .build()
}

pub fn probe(url: &str, timeout: Duration) -> Option<ProbeResult> {
    gst::init().ok()?;
    let pipeline = gst::Pipeline::new();
    let source = gst::ElementFactory::make("uridecodebin")
        .property("uri", url)
        .property("caps", elementary_caps())
        .build()
        .ok()?;
    let sink = gst_app::AppSink::builder()
        .caps(&elementary_caps())
        .max_buffers(64)
        .drop(false)
        .sync(false)
        .build();
    pipeline.add_many([&source, sink.upcast_ref()]).ok()?;
    let audio_found: Arc<Mutex<Option<Vec<PmtAudio>>>> = Arc::new(Mutex::new(None));
    if let Some(bin) = source.dynamic_cast_ref::<gst::Bin>() {
        let found = audio_found.clone();
        bin.connect_deep_element_added(move |_, _, element| {
            let is_demux = element
                .factory()
                .is_some_and(|f| f.name() == "tsdemux");
            let Some(pad) = element.static_pad("sink").filter(|_| is_demux) else {
                return;
            };
            let found = found.clone();
            let finder = Mutex::new(PmtFinder::default());
            let _ = pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                if let Some(gst::PadProbeData::Buffer(b)) = &info.data
                    && let Ok(map) = b.map_readable()
                {
                    let mut finder = finder.lock().unwrap();
                    for packet in map.as_slice().as_chunks::<188>().0 {
                        if let Some(audio) = finder.push(packet) {
                            *found.lock().unwrap() = Some(audio);
                        }
                    }
                }
                gst::PadProbeReturn::Ok
            });
        });
    }
    let sink_weak = sink.downgrade();
    let pipeline_weak = pipeline.downgrade();
    source.connect_pad_added(move |_, pad| {
        let is_video = pad
            .current_caps()
            .unwrap_or_else(|| pad.query_caps(None))
            .structure(0)
            .is_some_and(|s| s.name().starts_with("video/"));
        let (Some(sink), Some(pipeline)) = (sink_weak.upgrade(), pipeline_weak.upgrade()) else {
            return;
        };
        if is_video
            && let Some(sink_pad) = sink.static_pad("sink")
            && !sink_pad.is_linked()
        {
            let _ = pad.link(&sink_pad);
            return;
        }
        if let Ok(fake) = gst::ElementFactory::make("fakesink")
            .property("sync", false)
            .property("async", false)
            .build()
            && pipeline.add(&fake).is_ok()
        {
            let _ = fake.sync_state_with_parent();
            if let Some(p) = fake.static_pad("sink") {
                let _ = pad.link(&p);
            }
        }
    });
    pipeline.set_state(gst::State::Playing).ok()?;
    let deadline = Instant::now() + timeout;
    let mut kept: Vec<u8> = Vec::new();
    let mut total = 0usize;
    let mut first_ts: Option<gst::ClockTime> = None;
    let mut last_ts: Option<gst::ClockTime> = None;
    let mut codec: Option<ScanCodec> = None;
    while Instant::now() < deadline && total < MAX_BYTES {
        let Some(sample) = sink.try_pull_sample(gst::ClockTime::from_mseconds(300)) else {
            if sink.is_eos() {
                break;
            }
            continue;
        };
        if codec.is_none() {
            codec = sample
                .caps()
                .and_then(|c| c.structure(0))
                .map(|s| match s.name().as_str() {
                    "video/x-h264" => ScanCodec::H264,
                    _ => ScanCodec::Mpeg2,
                });
        }
        let Some(buffer) = sample.buffer() else {
            continue;
        };
        if let Some(ts) = buffer.dts_or_pts() {
            first_ts.get_or_insert(ts);
            last_ts = Some(ts);
        }
        if let Ok(map) = buffer.map_readable() {
            total += map.len();
            if kept.len() < KEEP_BYTES {
                kept.extend_from_slice(map.as_slice());
            }
        }
        if let (Some(a), Some(b)) = (first_ts, last_ts)
            && b.saturating_sub(a).nseconds() >= WANT_SPAN.as_nanos() as u64
            && kept.len() >= KEEP_BYTES / 4
        {
            break;
        }
    }
    let _ = pipeline.set_state(gst::State::Null);
    let scan = match codec? {
        ScanCodec::H264 => scan_h264(&kept)?,
        ScanCodec::Mpeg2 => scan_mpeg2(&kept)?,
    };
    let mut facts = StreamFacts::from_scan(&scan);
    facts.bitrate = match (first_ts, last_ts) {
        (Some(a), Some(b)) if b > a => {
            let secs = b.saturating_sub(a).nseconds() as f64 / 1e9;
            (secs >= 0.5).then(|| (total as f64 * 8.0 / secs) as u64)
        }
        _ => None,
    };
    Some(ProbeResult {
        facts,
        audio: audio_found.lock().unwrap().take().unwrap_or_default(),
    })
}

pub fn decoded_interlace(structure: &gst::StructureRef) -> Option<Interlace> {
    let mode = structure.get::<String>("interlace-mode").ok();
    let order = structure.get::<String>("field-order").ok();
    Interlace::from_caps(mode.as_deref(), order.as_deref())
}
