use std::sync::Mutex;

use gstreamer as gst;
use gstreamer::glib;
use gstreamer::prelude::*;
use gstreamer::subclass::prelude::*;

pub const FACTORY: &str = "tvbenchaudiosink";

#[derive(Clone, Debug, PartialEq)]
pub struct SinkChoice {
    pub factory: String,
    pub device: Option<String>,
    pub delay_ms: i32,
}

impl Default for SinkChoice {
    fn default() -> Self {
        SinkChoice {
            factory: "alsasink".into(),
            device: None,
            delay_ms: 0,
        }
    }
}

static CHOICE: Mutex<Option<SinkChoice>> = Mutex::new(None);
static FAKE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn use_fake() {
    FAKE.store(true, std::sync::atomic::Ordering::SeqCst);
    lumina_video_core::linux_video::set_audio_sink(Some("fakesink"));
}

pub fn is_fake() -> bool {
    FAKE.load(std::sync::atomic::Ordering::SeqCst)
}
static LIVE: Mutex<Option<glib::WeakRef<gst::Element>>> = Mutex::new(None);

pub fn choice() -> SinkChoice {
    CHOICE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

fn offset_ns(delay_ms: i32) -> i64 {
    delay_ms as i64 * 1_000_000
}

pub fn install(mut choice: SinkChoice) -> bool {
    if is_fake() {
        choice.factory = "fakesink".into();
        choice.device = None;
    }
    if gst::init().is_err() {
        return false;
    }
    static REGISTERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ok = *REGISTERED.get_or_init(|| {
        gst::Element::register(
            None,
            FACTORY,
            gst::Rank::NONE,
            imp_type::TvSink::static_type(),
        )
        .is_ok()
    });
    if ok {
        *CHOICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(choice);
        lumina_video_core::linux_video::set_audio_sink(Some(FACTORY));
    }
    ok
}

pub fn set_choice(choice: SinkChoice) {
    let delay = choice.delay_ms;
    *CHOICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(choice);
    apply_delay(delay);
}

pub fn apply_delay(delay_ms: i32) {
    if let Some(c) = CHOICE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        c.delay_ms = delay_ms;
    }
    let live = LIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|w| w.upgrade());
    if let Some(el) = live
        && el.find_property("ts-offset").is_some()
    {
        el.set_property("ts-offset", offset_ns(delay_ms));
    }
}

pub fn live_delay_ms() -> Option<i32> {
    let live = LIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|w| w.upgrade())?;
    let ns: i64 = live.property("ts-offset");
    Some((ns / 1_000_000) as i32)
}

pub fn live_device() -> Option<String> {
    let live = LIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|w| w.upgrade())?;
    live.find_property("device")?;
    live.property::<Option<String>>("device")
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct TvSink;

    #[glib::object_subclass]
    impl ObjectSubclass for TvSink {
        const NAME: &'static str = "TvbenchAudioSink";
        type Type = super::imp_type::TvSink;
        type ParentType = gst::Bin;
    }

    fn make_inner(c: &SinkChoice) -> gst::Element {
        let mut names = vec![c.factory.as_str()];
        if c.factory == "alsasink" && c.device.is_none() {
            names.push("autoaudiosink");
        }
        names.push("fakesink");
        for name in names {
            if let Ok(el) = gst::ElementFactory::make(name).build() {
                if let Some(dev) = &c.device
                    && el.find_property("device").is_some()
                {
                    el.set_property("device", dev);
                }
                if el.find_property("ts-offset").is_some() {
                    el.set_property("ts-offset", offset_ns(c.delay_ms));
                }
                if name != "fakesink" && !opens(&el) {
                    continue;
                }
                return el;
            }
        }
        gst::ElementFactory::make("fakesink").build().unwrap()
    }

    fn opens(el: &gst::Element) -> bool {
        let ok = el.set_state(gst::State::Ready).is_ok();
        let _ = el.set_state(gst::State::Null);
        ok
    }

    impl ObjectImpl for TvSink {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            let inner = make_inner(&choice());
            obj.add(&inner).unwrap();
            if let Some(pad) = inner.static_pad("sink")
                && let Ok(builder) = gst::GhostPad::builder_with_target(&pad)
            {
                let ghost = builder.name("sink").build();
                obj.add_pad(&ghost).unwrap();
            }
            *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(inner.downgrade());
        }
    }

    impl GstObjectImpl for TvSink {}

    impl ElementImpl for TvSink {
        fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
            static META: std::sync::OnceLock<gst::subclass::ElementMetadata> =
                std::sync::OnceLock::new();
            Some(META.get_or_init(|| {
                gst::subclass::ElementMetadata::new(
                    "tvbench audio sink",
                    "Sink/Audio",
                    "Audio sink on the chosen output with an A/V offset",
                    "tvbench",
                )
            }))
        }
    }

    impl BinImpl for TvSink {}
}

pub mod imp_type {
    use super::*;

    glib::wrapper! {
        pub struct TvSink(ObjectSubclass<super::imp::TvSink>)
            @extends gst::Bin, gst::Element, gst::Object;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sink_uses_the_chosen_factory_device_and_live_delay() {
        assert!(install(SinkChoice {
            factory: "fakesink".into(),
            device: None,
            delay_ms: 100,
        }));
        let el = gst::ElementFactory::make(FACTORY).build().unwrap();
        assert!(el.static_pad("sink").is_some());
        assert_eq!(live_delay_ms(), Some(100));
        apply_delay(-250);
        assert_eq!(live_delay_ms(), Some(-250));
        assert_eq!(choice().delay_ms, -250);
        set_choice(SinkChoice {
            factory: "fakesink".into(),
            device: Some("ignored".into()),
            delay_ms: 50,
        });
        assert_eq!(live_delay_ms(), Some(50));
        assert_eq!(live_device(), None);
    }

    #[test]
    fn an_output_that_cannot_open_falls_back_to_a_fake_sink() {
        assert!(install(SinkChoice {
            factory: "alsasink".into(),
            device: Some("hw:CARD=nosuchcard,DEV=0".into()),
            delay_ms: 0,
        }));
        let el = gst::ElementFactory::make(FACTORY).build().unwrap();
        let bin = el.downcast::<gst::Bin>().unwrap();
        let inner = bin.iterate_elements().into_iter().flatten().next().unwrap();
        assert_eq!(inner.factory().unwrap().name(), "fakesink");
    }

    #[test]
    fn a_missing_factory_falls_back_to_a_fake_sink() {
        assert!(install(SinkChoice {
            factory: "no-such-sink".into(),
            device: None,
            delay_ms: 0,
        }));
        let el = gst::ElementFactory::make(FACTORY).build().unwrap();
        assert!(el.static_pad("sink").is_some());
    }
}
