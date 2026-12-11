use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::audio_out::{Output, pipewire_node, playable_device};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SinkChoice {
    pub device: Option<String>,
    pub delay_ms: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveSink {
    pub device: String,
    pub underruns: u64,
    pub queued_ms: Option<u32>,
    pub buffer_ms: Option<u32>,
}

static CHOICE: Mutex<Option<SinkChoice>> = Mutex::new(None);
static FAKE: AtomicBool = AtomicBool::new(false);
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);
static LIVE: Mutex<Option<LiveSink>> = Mutex::new(None);

pub fn choice_for(target: &tv_core::audio::settings::SinkTarget, delay_ms: i32) -> SinkChoice {
    use tv_core::audio::settings::SinkTarget;
    let device = match target {
        SinkTarget::SystemDefault | SinkTarget::Unset => None,
        SinkTarget::Named(n) => Some(pipewire_node(n)),
        SinkTarget::Alsa(d) => Some(playable_device(d)),
    };
    SinkChoice { device, delay_ms }
}

pub fn use_fake() {
    FAKE.store(true, Ordering::SeqCst);
}

pub fn use_real() {
    FAKE.store(false, Ordering::SeqCst);
}

pub fn is_fake() -> bool {
    FAKE.load(Ordering::SeqCst) || std::env::var_os("TVBENCH_FAKE_AUDIO").is_some()
}

pub fn install(choice: SinkChoice) -> bool {
    *CHOICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(choice);
    true
}

pub fn choice() -> SinkChoice {
    CHOICE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

pub fn apply_delay(delay_ms: i32) {
    let mut c = CHOICE.lock().unwrap_or_else(|e| e.into_inner());
    c.get_or_insert_with(SinkChoice::default).delay_ms = delay_ms;
}

pub fn last_error() -> Option<String> {
    LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn open(choice: &SinkChoice) -> Output {
    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if is_fake() {
        return Output::null();
    }
    let device = choice.device.clone().unwrap_or_else(|| "default".into());
    let tried = [Some(device.clone()), (device != "default").then(|| "default".into())];
    for name in tried.into_iter().flatten() {
        match Output::open(&name) {
            Ok(out) => return out,
            Err(e) => {
                log::warn!("audio output {e}");
                *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
            }
        }
    }
    Output::null()
}

pub fn publish(out: &Output) {
    let r = out.report();
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(LiveSink {
        device: out.name().to_string(),
        underruns: r.underruns,
        queued_ms: r.queued_ms,
        buffer_ms: out.buffer_ms(),
    });
}

pub fn clear_live() {
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn live() -> Option<LiveSink> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn live_delay_ms() -> Option<i32> {
    live().map(|_| choice().delay_ms)
}

pub fn play_tone(choice: &SinkChoice) -> Result<(), String> {
    let mut out = if is_fake() {
        Output::null()
    } else {
        let device = choice.device.clone().unwrap_or_else(|| "default".into());
        Output::open(&device)?
    };
    for chunk in crate::audio_out::tone(1.0, 440.0, 0.3).chunks(960 * 2) {
        out.write(chunk)?;
    }
    out.drain();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::audio::settings::SinkTarget;

    #[test]
    fn each_settings_target_names_an_alsa_device() {
        assert_eq!(choice_for(&SinkTarget::SystemDefault, 0).device, None);
        assert_eq!(choice_for(&SinkTarget::Unset, 0).device, None);
        assert_eq!(
            choice_for(&SinkTarget::Named("tvb-null".into()), 0).device.as_deref(),
            Some("pipewire:NODE=tvb-null")
        );
        assert_eq!(
            choice_for(&SinkTarget::Alsa("hw:CARD=vc4hdmi0,DEV=0".into()), 40),
            SinkChoice {
                device: Some("plughw:CARD=vc4hdmi0,DEV=0".into()),
                delay_ms: 40
            }
        );
    }

    #[test]
    fn an_output_that_cannot_open_falls_back_and_keeps_the_reason() {
        let out = open(&SinkChoice {
            device: Some("hw:CARD=nosuchcard,DEV=0".into()),
            delay_ms: 0,
        });
        assert!(!out.name().contains("nosuchcard"));
        assert!(out.name() == "default" || last_error().is_some_and(|e| e.contains("default")));
    }

    #[test]
    fn the_delay_follows_the_last_setting() {
        install(SinkChoice {
            device: None,
            delay_ms: 100,
        });
        apply_delay(-250);
        assert_eq!(choice().delay_ms, -250);
    }
}
