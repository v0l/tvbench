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
pub fn cap_of_entry(e: &hwmedia::CodecCaps) -> Option<DecoderCap> {
    if e.media != hwmedia::Media::Video
        || e.direction != hwmedia::Direction::Decode
        || e.implementation != hwmedia::Implementation::Hardware
    {
        return None;
    }
    let codec = codec_of_decoder(e.codec.name())?;
    Some(DecoderCap {
        codec: codec.into(),
        profiles: e.profiles.iter().map(|p| p.profile.to_string()).collect(),
        max_width: Some(e.max_width).filter(|w| *w > 0),
        max_height: Some(e.max_height).filter(|h| *h > 0),
    })
}

#[cfg(feature = "desktop")]
pub fn hardware_decoder_caps() -> Vec<DecoderCap> {
    let mut out: Vec<DecoderCap> = Vec::new();
    for cap in hwmedia::default_backend()
        .capabilities()
        .entries
        .iter()
        .filter_map(cap_of_entry)
    {
        if !out.contains(&cap) {
            out.push(cap);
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
    DecoderCaps {
        known: true,
        hardware: hardware_decoder_caps(),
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
    fn a_hardware_decode_entry_becomes_a_capability_and_others_do_not() {
        let mut e = hwmedia::CodecCaps::new(
            hwmedia::Media::Video,
            hwmedia::Direction::Decode,
            hwmedia::Codec::Hevc,
            hwmedia::Implementation::Hardware,
        );
        e.max_width = 8192;
        e.max_height = 4096;
        e.profiles = vec![hwmedia::ProfileCaps {
            profile: 1,
            max_level: 186,
        }];
        let cap = cap_of_entry(&e).unwrap();
        assert_eq!(cap.codec, "hevc");
        assert_eq!(cap.profiles, vec!["1"]);
        assert_eq!((cap.max_width, cap.max_height), (Some(8192), Some(4096)));
        e.implementation = hwmedia::Implementation::NotHardware;
        assert_eq!(cap_of_entry(&e), None);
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
