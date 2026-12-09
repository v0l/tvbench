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

static DEMOTED: Mutex<Vec<(String, gst::Rank)>> = Mutex::new(Vec::new());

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

pub fn prefer_software(on: bool) -> bool {
    if gst::init().is_err() {
        return false;
    }
    let registry = gst::Registry::get();
    let mut saved = DEMOTED.lock().unwrap_or_else(|e| e.into_inner());
    if on {
        for name in hardware_decoder_names() {
            if saved.iter().any(|(n, _)| *n == name) {
                continue;
            }
            if let Some(f) = registry.lookup_feature(&name) {
                saved.push((name, f.rank()));
                f.set_rank(gst::Rank::NONE);
            }
        }
    } else {
        for (name, rank) in saved.drain(..) {
            if let Some(f) = registry.lookup_feature(&name) {
                f.set_rank(rank);
            }
        }
    }
    true
}

pub fn software_preferred() -> bool {
    !DEMOTED.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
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
    fn software_preference_ranks_every_hardware_decoder_below_none_and_restores_them() {
        gst::init().unwrap();
        let registry = gst::Registry::get();
        let names = hardware_decoder_names();
        let before: Vec<_> = names
            .iter()
            .map(|n| registry.lookup_feature(n).unwrap().rank())
            .collect();
        let software = registry.lookup_feature("avdec_h264").map(|f| f.rank());
        assert!(prefer_software(true));
        for n in &names {
            assert_eq!(registry.lookup_feature(n).unwrap().rank(), gst::Rank::NONE, "{n}");
        }
        assert_eq!(registry.lookup_feature("avdec_h264").map(|f| f.rank()), software);
        assert!(software_preferred() || names.is_empty());
        assert!(prefer_software(false));
        let after: Vec<_> = names
            .iter()
            .map(|n| registry.lookup_feature(n).unwrap().rank())
            .collect();
        assert_eq!(before, after);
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
