use std::sync::Mutex;

use gstreamer as gst;
use gstreamer::glib;
use gstreamer::prelude::*;
use gstreamer::subclass::prelude::*;

pub const FACTORY: &str = "tvbenchaudiosink";
pub const SYSTEM_FACTORY: &str = "system";

static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

pub fn last_error() -> Option<String> {
    LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn live_factory() -> Option<String> {
    let live = LIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|w| w.upgrade())?;
    live.factory().map(|f| f.name().to_string())
}

pub fn choice_for(target: &tv_core::audio::settings::SinkTarget, delay_ms: i32) -> SinkChoice {
    use tv_core::audio::settings::SinkTarget;
    match target {
        SinkTarget::SystemDefault => SinkChoice {
            factory: SYSTEM_FACTORY.into(),
            device: None,
            delay_ms,
        },
        SinkTarget::Named(n) => SinkChoice {
            factory: SYSTEM_FACTORY.into(),
            device: Some(n.clone()),
            delay_ms,
        },
        SinkTarget::Alsa(d) => SinkChoice {
            factory: "alsasink".into(),
            device: Some(d.clone()),
            delay_ms,
        },
        SinkTarget::Unset => SinkChoice {
            factory: "alsasink".into(),
            device: None,
            delay_ms,
        },
    }
}

pub fn play_tone(choice: &SinkChoice) -> Result<(), String> {
    gst::init().map_err(|e| e.to_string())?;
    let (inner, live) = imp::make_inner_pub(choice);
    if let Some(err) = last_error() {
        return Err(err);
    }
    if live.factory().is_some_and(|f| f.name() == "fakesink") && !is_fake() {
        return Err("no audio sink is available".to_string());
    }
    let pipeline = gst::Pipeline::new();
    let src = gst::ElementFactory::make("audiotestsrc")
        .property("num-buffers", 50i32)
        .property("samplesperbuffer", 960i32)
        .property("freq", 440.0f64)
        .property("volume", 0.3f64)
        .build()
        .map_err(|e| e.to_string())?;
    pipeline.add_many([&src, &inner]).map_err(|e| e.to_string())?;
    src.link(&inner).map_err(|e| e.to_string())?;
    let bus = pipeline.bus().ok_or("no bus")?;
    pipeline.set_state(gst::State::Playing).map_err(|e| e.to_string())?;
    let msg = bus.timed_pop_filtered(
        gst::ClockTime::from_seconds(5),
        &[gst::MessageType::Eos, gst::MessageType::Error],
    );
    let _ = pipeline.set_state(gst::State::Null);
    match msg.as_ref().map(|m| m.view()) {
        Some(gst::MessageView::Error(e)) => Err(e.error().to_string()),
        Some(gst::MessageView::Eos(_)) => Ok(()),
        _ => Err("the tone did not finish".to_string()),
    }
}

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

pub fn live_buffer_ms() -> Option<u32> {
    let live = LIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|w| w.upgrade())?;
    let pos = live.query_position::<gst::ClockTime>()?;
    crate::audio_probe::queued_ms(pos.nseconds())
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

    pub fn playable_device(device: &str) -> String {
        match device.strip_prefix("hw:") {
            Some(rest) => format!("plughw:{rest}"),
            None => device.to_string(),
        }
    }

    pub fn convert_chain(
        sink: &gst::Element,
        device_caps: Option<&gst::Caps>,
    ) -> Result<gst::Bin, glib::BoolError> {
        let bin = gst::Bin::new();
        let convert = gst::ElementFactory::make("audioconvert").build()?;
        let resample = gst::ElementFactory::make("audioresample").build()?;
        let mut chain = vec![convert.clone(), resample];
        if let Some(caps) = device_caps {
            chain.push(
                gst::ElementFactory::make("capsfilter")
                    .property("caps", caps)
                    .build()?,
            );
        }
        chain.push(sink.clone());
        bin.add_many(&chain)?;
        gst::Element::link_many(&chain)?;
        let pad = convert
            .static_pad("sink")
            .ok_or_else(|| glib::bool_error!("audioconvert has no sink pad"))?;
        let ghost = gst::GhostPad::builder_with_target(&pad)?
            .name("sink")
            .build();
        bin.add_pad(&ghost)?;
        Ok(bin)
    }

    pub fn candidates(c: &SinkChoice) -> Vec<&str> {
        let mut names = if c.factory == SYSTEM_FACTORY {
            vec!["pipewiresink", "pulsesink", "autoaudiosink"]
        } else {
            vec![c.factory.as_str()]
        };
        if c.factory == "alsasink" && c.device.is_none() {
            names.push("autoaudiosink");
        }
        names.push("fakesink");
        names
    }

    pub fn open_error(el: &gst::Element) -> Option<String> {
        let bus = gst::Bus::new();
        el.set_bus(Some(&bus));
        let ok = el.set_state(gst::State::Ready).is_ok();
        let _ = el.set_state(gst::State::Null);
        let text = bus
            .pop_filtered(&[gst::MessageType::Error])
            .map(|m| match m.view() {
                gst::MessageView::Error(e) => {
                    let detail = e.debug().map(|d| format!(" ({d})")).unwrap_or_default();
                    format!("{}{}", e.error(), detail)
                }
                _ => String::new(),
            });
        el.set_bus(None::<&gst::Bus>);
        match (ok, text) {
            (true, None) => None,
            (_, Some(t)) => Some(t),
            (false, None) => Some("the sink would not open".to_string()),
        }
    }

    pub fn make_inner_pub(c: &SinkChoice) -> (gst::Element, gst::Element) {
        make_inner(c)
    }

    fn make_inner(c: &SinkChoice) -> (gst::Element, gst::Element) {
        *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
        for name in candidates(c) {
            if let Ok(el) = gst::ElementFactory::make(name).build() {
                if let Some(dev) = &c.device {
                    if el.find_property("device").is_some() {
                        let dev = if name == "alsasink" {
                            playable_device(dev)
                        } else {
                            dev.clone()
                        };
                        el.set_property("device", dev);
                    } else if el.find_property("target-object").is_some() {
                        el.set_property("target-object", dev.as_str());
                    }
                }
                if el.find_property("ts-offset").is_some() {
                    el.set_property("ts-offset", offset_ns(c.delay_ms));
                }
                if name != "fakesink"
                    && let Some(err) = open_error(&el)
                {
                    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(format!("{name}: {err}"));
                    continue;
                }
                if name == "fakesink" {
                    el.set_property("sync", true);
                    return (el.clone(), el);
                }
                *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
                if let Ok(bin) = convert_chain(&el, None) {
                    return (bin.upcast(), el);
                }
                return (el.clone(), el);
            }
        }
        let el = gst::ElementFactory::make("fakesink").build().unwrap();
        (el.clone(), el)
    }

    impl ObjectImpl for TvSink {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            let (inner, live) = make_inner(&choice());
            obj.add(&inner).unwrap();
            if let Some(pad) = inner.static_pad("sink")
                && let Ok(builder) = gst::GhostPad::builder_with_target(&pad)
            {
                let ghost = builder.name("sink").build();
                obj.add_pad(&ghost).unwrap();
            }
            *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(live.downgrade());
            if let Some(ghost) = obj.static_pad("sink") {
                crate::audio_probe::attach(&ghost);
            }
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
    use super::imp::{convert_chain, playable_device};
    use super::*;

    fn plays_through_a_device_that_takes(caps: &str, source: &str) -> bool {
        gst::init().unwrap();
        let device_caps: gst::Caps = caps.parse().unwrap();
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", false)
            .build()
            .unwrap();
        let chain = convert_chain(&sink, Some(&device_caps)).unwrap();
        let pipeline = gst::Pipeline::new();
        let src = gst::ElementFactory::make("audiotestsrc")
            .property("num-buffers", 20i32)
            .build()
            .unwrap();
        let filter = gst::ElementFactory::make("capsfilter")
            .property("caps", source.parse::<gst::Caps>().unwrap())
            .build()
            .unwrap();
        pipeline
            .add_many([&src, &filter, chain.upcast_ref()])
            .unwrap();
        gst::Element::link_many([&src, &filter, chain.upcast_ref()]).unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        let bus = pipeline.bus().unwrap();
        let msg = bus.timed_pop_filtered(
            gst::ClockTime::from_seconds(10),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        );
        let _ = pipeline.set_state(gst::State::Null);
        matches!(msg.map(|m| m.type_()), Some(gst::MessageType::Eos))
    }

    const ONLY: &str = "audio/x-raw,format=S16LE,rate=48000,channels=2,layout=interleaved";

    #[test]
    fn a_device_taking_only_s16_48k_stereo_plays_f32_44100() {
        assert!(plays_through_a_device_that_takes(
            ONLY,
            "audio/x-raw,format=F32LE,rate=44100,channels=2"
        ));
    }

    #[test]
    fn a_device_taking_only_s16_48k_stereo_plays_decoded_5_1() {
        assert!(plays_through_a_device_that_takes(
            ONLY,
            "audio/x-raw,format=F32LE,rate=48000,channels=6"
        ));
    }

    #[test]
    fn a_raw_hw_device_is_opened_through_plughw_so_the_stream_is_converted() {
        assert_eq!(
            playable_device("hw:CARD=vc4hdmi0,DEV=0"),
            "plughw:CARD=vc4hdmi0,DEV=0"
        );
        assert_eq!(
            playable_device("plughw:CARD=x,DEV=0"),
            "plughw:CARD=x,DEV=0"
        );
        assert_eq!(playable_device("default"), "default");
    }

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
