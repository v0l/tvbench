use std::sync::{Mutex, Once};

use gstreamer as gst;
use gstreamer::prelude::*;

use crate::player::DecoderPick;

static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
static INSTALL: Once = Once::new();

pub fn factory_candidates(instance: &str) -> Vec<&str> {
    let instance = instance.split(':').next().unwrap_or("");
    let mut out = Vec::new();
    let mut end = instance.len();
    while end > 0 && instance.as_bytes()[end - 1].is_ascii_digit() {
        end -= 1;
        let head = instance[..end].trim_end_matches('-');
        if head.len() > 2 {
            out.push(head);
        }
    }
    out.reverse();
    out
}

pub fn is_video_decoder(klass: &str) -> bool {
    klass.contains("Decoder") && klass.contains("Video")
}

pub fn is_hardware(klass: &str) -> bool {
    klass.contains("Hardware")
}

fn video_decoder_klass(factory: &str) -> Option<String> {
    let klass = gst::ElementFactory::find(factory)?
        .metadata("klass")?
        .to_string();
    is_video_decoder(&klass).then_some(klass)
}

fn note(instance: &str) {
    let Some(name) = factory_candidates(instance).into_iter().next_back() else {
        return;
    };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.iter().any(|s| s == name) {
        seen.push(name.to_string());
    }
}

pub fn install() {
    INSTALL.call_once(|| {
        if gst::init().is_err() {
            return;
        }
        gst::log::set_active(true);
        gst::log::set_default_threshold(gst::DebugLevel::Info);
        gst::log::set_threshold_from_string("GST_ELEMENT_PADS:5", false);
        if std::env::var_os("GST_DEBUG").is_none() {
            gst::log::remove_default_log_function();
        }
        let _handle = gst::log::add_log_function(
            move |category, level, _file, _func, _line, obj, message| {
                if level <= gst::DebugLevel::Warning {
                    if let Some(text) = message.get() {
                        log::warn!(
                            "gstreamer {}: {}",
                            category.name(),
                            tv_core::redact::hide_urls(text.as_str())
                        );
                    }
                    return;
                }
                if let Some(obj) = obj {
                    note(&obj.to_string());
                }
            },
        );
    });
}

pub fn reset() {
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn hardware_decoder_names() -> Vec<String> {
    if gst::init().is_err() {
        return Vec::new();
    }
    gst::Registry::get()
        .features(gst::ElementFactory::static_type())
        .into_iter()
        .filter_map(|f| {
            let factory = f.downcast::<gst::ElementFactory>().ok()?;
            let klass = factory.metadata("klass")?;
            (is_video_decoder(klass) && is_hardware(klass)).then(|| factory.name().to_string())
        })
        .collect()
}

static PINNED: Mutex<Vec<(String, gst::Rank)>> = Mutex::new(Vec::new());

pub fn device_of_factory(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("nv")?.strip_suffix("dec")?;
    match rest.rsplit_once("device") {
        Some((_, n)) => n.parse().ok(),
        None => Some(0),
    }
}

fn render_node_of_factory(name: &str) -> Option<String> {
    let rest = name.strip_prefix("varenderD")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then(|| format!("renderD{digits}"))
}

fn handles(factory: &gst::ElementFactory, codec: &str, width: u32, height: u32) -> bool {
    factory.static_pad_templates().iter().any(|t| {
        t.direction() == gst::PadDirection::Sink
            && t.caps().iter().any(|s| {
                crate::platform::cap_of_structure(s).is_some_and(|c| {
                    c.codec == codec
                        && c.max_width.is_none_or(|w| w >= width)
                        && c.max_height.is_none_or(|h| h >= height)
                })
            })
    })
}

pub fn candidates_for(
    need: &crate::decode_attempts::StreamNeed,
) -> Vec<crate::decode_attempts::DecodeCandidate> {
    use crate::decode_attempts::{DecodeCandidate, DecodeDevice};
    if gst::init().is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut software: Option<(String, i32)> = None;
    let factories = gst::Registry::get().features(gst::ElementFactory::static_type());
    for f in factories {
        let Ok(factory) = f.downcast::<gst::ElementFactory>() else {
            continue;
        };
        let Some(klass) = factory.metadata("klass") else {
            continue;
        };
        if !is_video_decoder(klass) || !handles(&factory, &need.codec, need.width, need.height) {
            continue;
        }
        let rank = i32::from(factory.rank());
        let name = factory.name().to_string();
        if !is_hardware(klass) {
            if software.as_ref().is_none_or(|(_, r)| rank > *r) {
                software = Some((name, rank));
            }
            continue;
        }
        let device = if let Some(n) = device_of_factory(&name) {
            Some(DecodeDevice {
                key: format!("cuda:{n}"),
                label: format!("GPU {n}"),
            })
        } else if let Some(node) = render_node_of_factory(&name) {
            Some(DecodeDevice {
                key: format!("drm:{node}"),
                label: format!("render node {node}"),
            })
        } else if name.starts_with("va") {
            Some(DecodeDevice {
                key: "drm:default".into(),
                label: "default render node".into(),
            })
        } else {
            None
        };
        out.push(DecodeCandidate::hardware(&name, device, rank));
    }
    match software {
        Some((name, rank)) => out.push(DecodeCandidate::software(&name, rank)),
        None => out.push(DecodeCandidate::software("software", 0)),
    }
    out
}

pub fn pin(factory: Option<&str>, hardware: bool) -> Result<(), String> {
    gst::init().map_err(|e| format!("the decoder registry is not available: {e}"))?;
    let registry = gst::Registry::get();
    let mut saved = PINNED.lock().unwrap_or_else(|e| e.into_inner());
    for (name, rank) in saved.drain(..) {
        if let Some(f) = registry.lookup_feature(&name) {
            f.set_rank(rank);
        }
    }
    let Some(chosen) = factory else {
        return Ok(());
    };
    if hardware && registry.lookup_feature(chosen).is_none() {
        return Err(format!("{chosen} is not installed on this machine"));
    }
    for name in hardware_decoder_names() {
        if name == chosen {
            continue;
        }
        if let Some(f) = registry.lookup_feature(&name) {
            saved.push((name, f.rank()));
            f.set_rank(gst::Rank::NONE);
        }
    }
    if hardware && let Some(f) = registry.lookup_feature(chosen) {
        saved.push((chosen.to_string(), f.rank()));
        f.set_rank(gst::Rank::PRIMARY + 1000);
    }
    Ok(())
}

pub fn options_for(
    need: &crate::decode_attempts::StreamNeed,
) -> crate::decode_attempts::DecodeOptions {
    crate::decode_attempts::DecodeOptions {
        candidates: candidates_for(need),
        devices: crate::gpu_memory::cuda_devices(),
    }
}

pub fn software_preferred() -> bool {
    !PINNED.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

pub fn picked() -> Option<DecoderPick> {
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    seen.iter().rev().find_map(|name| {
        let klass = video_decoder_klass(name)?;
        Some(DecoderPick {
            element: name.clone(),
            hardware: is_hardware(&klass),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_names_come_out_of_element_instance_names() {
        assert!(factory_candidates("avdec_h265-0").contains(&"avdec_h265"));
        assert!(factory_candidates("avdec_h2650:sink").contains(&"avdec_h265"));
        assert!(factory_candidates("v4l2slh265dec12").contains(&"v4l2slh265dec"));
        assert!(factory_candidates("queue").is_empty());
    }

    #[test]
    fn klass_decides_hardware_or_software() {
        assert!(is_video_decoder("Codec/Decoder/Video"));
        assert!(!is_hardware("Codec/Decoder/Video"));
        assert!(is_hardware("Codec/Decoder/Video/Hardware"));
        assert!(!is_video_decoder("Codec/Decoder/Audio"));
    }

    #[test]
    fn pinning_one_decoder_ranks_the_others_at_none_and_the_next_pin_restores_every_rank() {
        gst::init().unwrap();
        let registry = gst::Registry::get();
        let names = hardware_decoder_names();
        let before: Vec<_> = names
            .iter()
            .map(|n| registry.lookup_feature(n).unwrap().rank())
            .collect();
        let keep = names.first().cloned();
        assert!(pin(keep.as_deref(), true).is_ok());
        for n in names.iter().filter(|n| Some(*n) != keep.as_ref()) {
            assert_eq!(registry.lookup_feature(n).unwrap().rank(), gst::Rank::NONE, "{n}");
        }
        assert!(software_preferred() || names.is_empty());
        assert!(pin(None, false).is_ok());
        let after: Vec<_> = names
            .iter()
            .map(|n| registry.lookup_feature(n).unwrap().rank())
            .collect();
        assert_eq!(before, after);
        assert!(!software_preferred());
    }

    #[test]
    fn pinning_a_decoder_that_is_not_installed_fails_with_a_reason() {
        let err = pin(Some("nvh265device7dec"), true).unwrap_err();
        assert!(err.contains("not installed"), "{err}");
        assert!(pin(None, false).is_ok());
    }

    #[test]
    fn factory_names_map_to_cuda_devices_and_render_nodes() {
        assert_eq!(device_of_factory("nvh265dec"), Some(0));
        assert_eq!(device_of_factory("nvh265device1dec"), Some(1));
        assert_eq!(device_of_factory("nvh264device12dec"), Some(12));
        assert_eq!(device_of_factory("avdec_h265"), None);
        assert_eq!(render_node_of_factory("varenderD129h265dec").as_deref(), Some("renderD129"));
        assert_eq!(render_node_of_factory("vah265dec"), None);
    }

    #[test]
    fn a_decoder_made_after_install_is_the_one_picked() {
        use gst::prelude::*;
        install();
        reset();
        let e = gst::ElementFactory::make("avdec_h264").build().unwrap();
        let _ = e.set_state(gst::State::Ready);
        let pick = picked().expect("the created decoder is recorded");
        let _ = e.set_state(gst::State::Null);
        assert_eq!(pick.element, "avdec_h264");
        assert!(!pick.hardware);
        reset();
        assert_eq!(picked(), None);
    }
}
