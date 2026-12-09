#[cfg(feature = "desktop")]
use gstreamer as gst;
#[cfg(feature = "desktop")]
use tv_core::outlook::DecoderCap;
use tv_core::outlook::{DecoderCaps, Measurement};

use crate::bench::model::RunFile;

pub fn codec_of_caps_name(name: &str, mpegversion: Option<i32>) -> Option<&'static str> {
    match name {
        "video/x-h265" => Some("hevc"),
        "video/x-h264" => Some("h264"),
        "video/x-av1" => Some("av1"),
        "video/x-vp9" => Some("vp9"),
        "video/x-vp8" => Some("vp8"),
        "video/mpeg" if mpegversion == Some(2) => Some("mpeg2"),
        _ => None,
    }
}

pub fn codec_of_decoder(element: &str) -> Option<&'static str> {
    let e = element.to_lowercase();
    if e.contains("265") || e.contains("hevc") {
        Some("hevc")
    } else if e.contains("264") || e.contains("avc") {
        Some("h264")
    } else if e.contains("av1") || e.contains("dav1d") {
        Some("av1")
    } else if e.contains("vp9") {
        Some("vp9")
    } else if e.contains("vp8") {
        Some("vp8")
    } else if e.contains("mpeg2") {
        Some("mpeg2")
    } else {
        None
    }
}

#[cfg(feature = "desktop")]
fn range_max(s: &gst::StructureRef, field: &str) -> Option<u32> {
    if let Ok(v) = s.get::<i32>(field) {
        return Some(v.max(0) as u32);
    }
    s.get::<gst::IntRange<i32>>(field)
        .ok()
        .map(|r| r.max().max(0) as u32)
}

#[cfg(feature = "desktop")]
fn profiles_of(s: &gst::StructureRef) -> Vec<String> {
    let Ok(v) = s.value("profile") else {
        return Vec::new();
    };
    if let Ok(one) = v.get::<String>() {
        return vec![one];
    }
    if let Ok(list) = v.get::<gst::List>() {
        return list.iter().filter_map(|x| x.get::<String>().ok()).collect();
    }
    Vec::new()
}

#[cfg(feature = "desktop")]
pub fn cap_of_structure(s: &gst::StructureRef) -> Option<DecoderCap> {
    let mpeg = s.get::<i32>("mpegversion").ok();
    let codec = codec_of_caps_name(s.name().as_str(), mpeg)?;
    Some(DecoderCap {
        codec: codec.into(),
        profiles: profiles_of(s),
        max_width: range_max(s, "width"),
        max_height: range_max(s, "height"),
    })
}

#[cfg(feature = "desktop")]
pub fn hardware_decoders() -> Vec<DecoderCap> {
    let mut out: Vec<DecoderCap> = Vec::new();
    let list = gst::ElementFactory::factories_with_type(
        gst::ElementFactoryType::DECODER | gst::ElementFactoryType::MEDIA_VIDEO,
        gst::Rank::MARGINAL,
    );
    for f in list {
        let klass = f
            .metadata("klass")
            .map(|k| k.to_string())
            .unwrap_or_default();
        if !crate::decoder_probe::is_hardware(&klass) {
            continue;
        }
        for t in f.static_pad_templates() {
            if t.direction() != gst::PadDirection::Sink {
                continue;
            }
            let caps = t.caps();
            for s in caps.iter() {
                if let Some(cap) = cap_of_structure(s) {
                    out.push(cap);
                }
            }
        }
    }
    out
}

pub fn measurement_of(run: &RunFile) -> Option<Measurement> {
    if !run.complete || run.meta.player_error.is_some() || run.meta.player_stalled.is_some() {
        return None;
    }
    let o = &run.summary.as_ref()?.overall;
    let codec = codec_of_decoder(o.decoder.as_deref()?)?;
    let (w, h) = o.source.as_deref()?.split_once('x')?;
    let fps = o.decoded_fps.filter(|f| *f > 0.0)?;
    Some(Measurement {
        codec: codec.into(),
        bit_depth: None,
        width: w.parse().ok()?,
        height: h.parse().ok()?,
        hardware: o.hardware?,
        decoded_fps: fps,
    })
}

pub fn measurements_in(dir: &std::path::Path) -> Vec<Measurement> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<_> = read
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("bench-") && n.ends_with(".json"))
        })
        .collect();
    files.sort();
    files.reverse();
    files
        .iter()
        .take(40)
        .filter_map(|p| crate::bench::model::load(p).ok())
        .filter_map(|(run, _)| measurement_of(&run))
        .collect()
}

#[cfg(feature = "desktop")]
pub fn probe() -> DecoderCaps {
    if gst::init().is_err() {
        return DecoderCaps::default();
    }
    DecoderCaps {
        known: true,
        hardware: hardware_decoders(),
        measured: measurements_in(&crate::bench::record::default_dir()),
    }
}

#[cfg(not(feature = "desktop"))]
pub fn probe() -> DecoderCaps {
    DecoderCaps::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::model::Meta;
    use crate::bench::summary::{Stats, Summary};

    #[cfg(feature = "desktop")]
    #[test]
    fn a_decoder_sink_structure_becomes_a_capability() {
        gst::init().unwrap();
        let s = gst::Structure::builder("video/x-h265")
            .field("width", gst::IntRange::new(48, 8192))
            .field("height", 4096i32)
            .field("profile", gst::List::new(["main", "main-10"]))
            .build();
        let cap = cap_of_structure(&s).unwrap();
        assert_eq!(cap.codec, "hevc");
        assert_eq!(cap.profiles, vec!["main", "main-10"]);
        assert_eq!((cap.max_width, cap.max_height), (Some(8192), Some(4096)));
        let raw = gst::Structure::builder("video/x-raw").build();
        assert_eq!(cap_of_structure(&raw), None);
        let mpeg2 = gst::Structure::builder("video/mpeg")
            .field("mpegversion", 2i32)
            .build();
        assert_eq!(cap_of_structure(&mpeg2).unwrap().codec, "mpeg2");
    }

    #[test]
    fn decoder_names_give_the_codec() {
        assert_eq!(codec_of_decoder("v4l2slh265dec"), Some("hevc"));
        assert_eq!(codec_of_decoder("avdec_h264"), Some("h264"));
        assert_eq!(codec_of_decoder("v4l2convert"), None);
    }

    fn run(decoder: &str, hardware: bool, source: &str, fps: f32, complete: bool) -> RunFile {
        RunFile {
            meta: Meta::default(),
            complete,
            summary: Some(Summary {
                overall: Stats {
                    decoder: Some(decoder.into()),
                    hardware: Some(hardware),
                    source: Some(source.into()),
                    decoded_fps: Some(fps),
                    ..Stats::default()
                },
                ..Summary::default()
            }),
            ..RunFile::default()
        }
    }

    #[test]
    fn a_finished_bench_run_becomes_a_measurement_and_an_unfinished_one_does_not() {
        let m = measurement_of(&run("v4l2slh265dec", true, "3840x1600", 19.6, true)).unwrap();
        assert_eq!(m.codec, "hevc");
        assert_eq!((m.width, m.height, m.hardware), (3840, 1600, true));
        assert_eq!(m.decoded_fps, 19.6);
        assert_eq!(
            measurement_of(&run("v4l2slh265dec", true, "3840x1600", 19.6, false)),
            None
        );
    }
}
