use std::sync::{Mutex, Once};

use gstreamer as gst;

use crate::player::DecoderPick;

static LAST_DECODER: Mutex<Option<String>> = Mutex::new(None);
static INSTALL: Once = Once::new();

pub fn created_element(message: &str) -> Option<&str> {
    let rest = message.strip_prefix("creating element \"")?;
    rest.split('"').next().filter(|n| !n.is_empty())
}

pub fn is_video_decoder(klass: &str) -> bool {
    klass.contains("Decoder") && klass.contains("Video")
}

pub fn is_hardware(klass: &str) -> bool {
    klass.contains("Hardware")
}

pub fn install() {
    INSTALL.call_once(|| {
        if gst::init().is_err() {
            return;
        }
        gst::log::set_threshold_for_name("GST_ELEMENT_FACTORY", gst::DebugLevel::Info);
        let keep_default = std::env::var_os("GST_DEBUG").is_some();
        if !keep_default {
            gst::log::remove_default_log_function();
        }
        let handle = gst::log::add_log_function(
            move |category, level, _file, _func, _line, _obj, message| {
                let Some(text) = message.get() else { return };
                if level <= gst::DebugLevel::Warning {
                    log::warn!("gstreamer {}: {}", category.name(), text.as_str());
                    return;
                }
                if category.name() != "GST_ELEMENT_FACTORY" {
                    return;
                }
                let Some(name) = created_element(text.as_str()) else {
                    return;
                };
                if name.contains("dec") {
                    *LAST_DECODER.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(name.to_string());
                }
            },
        );
        std::mem::forget(handle);
    });
}

pub fn reset() {
    *LAST_DECODER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn picked() -> Option<DecoderPick> {
    let name = LAST_DECODER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()?;
    let factory = gst::ElementFactory::find(&name)?;
    let klass = factory.metadata("klass")?;
    is_video_decoder(klass).then(|| DecoderPick {
        element: name,
        hardware: is_hardware(klass),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_names_come_out_of_the_factory_log_line() {
        assert_eq!(
            created_element("creating element \"avdec_h265\""),
            Some("avdec_h265")
        );
        assert_eq!(created_element("creating element \"\""), None);
        assert_eq!(created_element("something else"), None);
    }

    #[test]
    fn klass_decides_hardware_or_software() {
        assert!(is_video_decoder("Codec/Decoder/Video"));
        assert!(!is_hardware("Codec/Decoder/Video"));
        assert!(is_hardware("Codec/Decoder/Video/Hardware"));
        assert!(!is_video_decoder("Codec/Decoder/Audio"));
    }

    #[test]
    fn a_decoder_made_after_install_is_the_one_picked() {
        install();
        reset();
        let Ok(_e) = gst::ElementFactory::make("avdec_h264").build() else {
            return;
        };
        let pick = picked().expect("the created decoder is recorded");
        assert_eq!(pick.element, "avdec_h264");
        assert!(!pick.hardware);
        reset();
        assert_eq!(picked(), None);
    }
}
