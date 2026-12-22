use std::path::Path;

use serde::{Deserialize, Serialize};

use super::host::Host;
use super::outputs::{Kind, Output};
use crate::badges::Bitstream;
use lumina_video_core::audio_passthrough::{Eld, EldFormat as Format, EldLayout as Layout};

pub const FILE: &str = "audio.toml";
pub const AUTO: &str = "auto";
pub const SYSTEM_DEFAULT: &str = "system";
pub const SINK_PREFIX: &str = "sink:";
pub const VOLUME_STEP: u32 = 5;
pub const DELAY_STEP_MS: i32 = 50;
pub const DELAY_LIMIT_MS: i32 = 500;
pub const PASSTHROUGH_IMPLEMENTED: bool = false;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelChoice {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "2.0")]
    Stereo,
    #[serde(rename = "5.1")]
    Surround51,
    #[serde(rename = "7.1")]
    Surround71,
}

pub const CHANNEL_CHOICES: [ChannelChoice; 4] = [
    ChannelChoice::Auto,
    ChannelChoice::Stereo,
    ChannelChoice::Surround51,
    ChannelChoice::Surround71,
];

impl ChannelChoice {
    pub fn label(self) -> &'static str {
        match self {
            ChannelChoice::Auto => "Auto",
            ChannelChoice::Stereo => "2.0",
            ChannelChoice::Surround51 => "5.1",
            ChannelChoice::Surround71 => "7.1",
        }
    }

    pub fn step(self, dir: i32) -> ChannelChoice {
        let i = CHANNEL_CHOICES.iter().position(|c| *c == self).unwrap_or(0) as i32;
        CHANNEL_CHOICES[(i + dir).clamp(0, CHANNEL_CHOICES.len() as i32 - 1) as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub output: String,
    pub channels: ChannelChoice,
    pub volume: u32,
    pub mute: bool,
    pub delay_ms: i32,
    pub passthrough: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        AudioSettings {
            output: AUTO.to_string(),
            channels: ChannelChoice::Auto,
            volume: 100,
            mute: false,
            delay_ms: 0,
            passthrough: false,
        }
    }
}

impl AudioSettings {
    pub fn step_volume(&mut self, dir: i32) {
        let next = self.volume as i32 + dir * VOLUME_STEP as i32;
        self.volume = next.clamp(0, 100) as u32;
    }

    pub fn step_delay(&mut self, dir: i32) {
        self.delay_ms =
            (self.delay_ms + dir * DELAY_STEP_MS).clamp(-DELAY_LIMIT_MS, DELAY_LIMIT_MS);
    }

    fn clamped(mut self) -> AudioSettings {
        self.volume = self.volume.min(100);
        self.delay_ms = self.delay_ms.clamp(-DELAY_LIMIT_MS, DELAY_LIMIT_MS);
        if self.output.trim().is_empty() {
            self.output = AUTO.to_string();
        }
        self
    }

    pub fn load(dir: &Path) -> (AudioSettings, Option<String>) {
        let reset = Some("audio.toml could not be read, audio settings were reset".to_string());
        let Ok(store) = crate::store::config_store(dir) else {
            return (AudioSettings::default(), None);
        };
        if store.problem(FILE).is_some() {
            return (AudioSettings::default(), reset);
        }
        let Some(raw) = store.setting_raw("audio").ok().flatten() else {
            return (AudioSettings::default(), None);
        };
        match serde_json::from_str::<AudioSettings>(&raw) {
            Ok(s) => (s.clamped(), None),
            Err(_) => (AudioSettings::default(), reset),
        }
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        crate::store::save_setting(dir, "audio", self)
    }
}

pub fn delay_label(ms: i32) -> String {
    if ms == 0 {
        "None".to_string()
    } else {
        format!("{ms:+} ms")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SinkTarget {
    SystemDefault,
    Named(String),
    Alsa(String),
    Unset,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub target: SinkTarget,
    pub ignored_raw: Option<String>,
    pub output: Option<Output>,
    pub fallback: Option<String>,
    pub channels: u32,
    pub layout: Layout,
    pub takes: Vec<Bitstream>,
    pub eld: Option<Eld>,
    pub delay_ms: i32,
    pub volume: u32,
    pub mute: bool,
}

impl Resolved {
    pub fn alsa_device(&self) -> Option<&str> {
        match &self.target {
            SinkTarget::Alsa(d) => Some(d.as_str()),
            _ => None,
        }
    }

    pub fn output_name(&self) -> String {
        if let SinkTarget::Named(n) = &self.target {
            return n.clone();
        }
        self.output
            .as_ref()
            .map(|o| o.name.clone())
            .unwrap_or_else(|| "System default".to_string())
    }

    pub fn receiver_line(&self) -> String {
        match &self.eld {
            Some(e) => format!("Receiver accepts: {}", e.accepts_compact()),
            None => "Receiver accepts: not reported".to_string(),
        }
    }
}

fn auto_output(outputs: &[Output]) -> Option<&Output> {
    outputs
        .iter()
        .find(|o| o.kind == Kind::Hdmi && o.connected == Some(true))
        .or_else(|| outputs.iter().find(|o| o.kind != Kind::Hdmi))
        .or_else(|| outputs.first())
}

pub fn takes_for(eld: Option<&Eld>, passthrough: bool) -> Vec<Bitstream> {
    if !(PASSTHROUGH_IMPLEMENTED && passthrough) {
        return Vec::new();
    }
    let Some(eld) = eld else {
        return Vec::new();
    };
    eld.bitstreams()
        .into_iter()
        .filter_map(|f| match f {
            Format::Ac3 => Some(Bitstream::Ac3),
            Format::Eac3 => Some(Bitstream::Eac3),
            Format::Dts => Some(Bitstream::Dts),
            Format::DtsHd => Some(Bitstream::DtsHd),
            Format::TrueHd => Some(Bitstream::TrueHd),
            _ => None,
        })
        .collect()
}

pub fn resolve(settings: &AudioSettings, outputs: &[Output]) -> Resolved {
    resolve_on(&Host::kiosk(), settings, outputs)
}

fn speaker_layout(settings: &AudioSettings, eld: Option<&Eld>) -> Layout {
    match settings.channels {
        ChannelChoice::Auto => eld.map(|e| e.layout()).unwrap_or(Layout::Stereo),
        ChannelChoice::Stereo => Layout::Stereo,
        ChannelChoice::Surround51 => Layout::Surround51,
        ChannelChoice::Surround71 => Layout::Surround71,
    }
}

fn is_system_pick(output: &str) -> bool {
    output == AUTO || output == SYSTEM_DEFAULT || output.starts_with(SINK_PREFIX)
}

fn resolve_system(settings: &AudioSettings, ignored_raw: Option<String>) -> Resolved {
    let target = match settings.output.strip_prefix(SINK_PREFIX) {
        Some(n) if !n.is_empty() => SinkTarget::Named(n.to_string()),
        _ => SinkTarget::SystemDefault,
    };
    let layout = speaker_layout(settings, None);
    Resolved {
        target,
        ignored_raw,
        output: None,
        fallback: None,
        channels: layout.channels(),
        layout,
        takes: Vec::new(),
        eld: None,
        delay_ms: settings.delay_ms,
        volume: settings.volume,
        mute: settings.mute,
    }
}

pub fn resolve_on(host: &Host, settings: &AudioSettings, outputs: &[Output]) -> Resolved {
    if host.uses_system_default() {
        if is_system_pick(&settings.output) {
            return resolve_system(settings, None);
        }
        if !host.raw_chosen {
            return resolve_system(settings, Some(settings.output.clone()));
        }
    }
    let mut fallback = None;
    let chosen = if settings.output == AUTO || settings.output == SYSTEM_DEFAULT {
        auto_output(outputs)
    } else {
        match outputs.iter().find(|o| o.id == settings.output) {
            Some(o) if o.is_usable() => Some(o),
            Some(o) => {
                fallback = Some(format!("{} not connected, using Auto", o.name));
                auto_output(outputs)
            }
            None => {
                fallback = Some("Chosen output is missing, using Auto".into());
                auto_output(outputs)
            }
        }
    };
    let eld = chosen
        .filter(|o| o.kind == Kind::Hdmi)
        .and_then(|o| o.eld.clone());
    let layout = speaker_layout(settings, eld.as_ref());
    Resolved {
        target: match chosen {
            Some(o) => SinkTarget::Alsa(o.alsa_device.clone()),
            None => SinkTarget::Unset,
        },
        ignored_raw: None,
        output: chosen.cloned(),
        fallback,
        channels: layout.channels(),
        layout,
        takes: takes_for(eld.as_ref(), settings.passthrough),
        eld,
        delay_ms: settings.delay_ms,
        volume: settings.volume,
        mute: settings.mute,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::host::{Os, Server};
    use lumina_video_core::audio_passthrough::EldSad as Sad;

    fn eld(speakers: u8, pcm: u8) -> Eld {
        Eld::from_descriptors(
            "TV",
            true,
            speakers,
            0,
            &[
                Sad {
                    format: Format::Lpcm,
                    max_channels: pcm,
                    rates_hz: vec![48000],
                    detail: 0,
                },
                Sad {
                    format: Format::TrueHd,
                    max_channels: 8,
                    rates_hz: vec![48000],
                    detail: 0,
                },
            ],
        )
    }

    fn hdmi(id: &str, name: &str, connected: bool, e: Option<Eld>) -> Output {
        Output {
            id: id.into(),
            name: name.into(),
            kind: Kind::Hdmi,
            alsa_device: format!("hw:CARD={id}"),
            connected: Some(connected),
            eld: e,
        }
    }

    fn usb() -> Output {
        Output {
            id: "Device:0".into(),
            name: "USB audio".into(),
            kind: Kind::Usb,
            alsa_device: "hw:CARD=Device,DEV=0".into(),
            connected: None,
            eld: None,
        }
    }

    #[test]
    fn defaults_are_the_documented_ones() {
        let d = AudioSettings::default();
        assert_eq!(d.output, "auto");
        assert_eq!(d.channels, ChannelChoice::Auto);
        assert_eq!(
            (d.volume, d.mute, d.delay_ms, d.passthrough),
            (100, false, 0, false)
        );
    }

    #[test]
    fn settings_round_trip_through_the_config_dir() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            AudioSettings::load(dir.path()),
            (AudioSettings::default(), None)
        );
        let s = AudioSettings {
            output: "vc4hdmi1:0".into(),
            channels: ChannelChoice::Surround51,
            volume: 35,
            mute: true,
            delay_ms: -150,
            passthrough: true,
        };
        s.save(dir.path()).unwrap();
        assert_eq!(AudioSettings::load(dir.path()), (s, None));
    }

    #[test]
    fn a_partial_file_keeps_defaults_and_out_of_range_values_clamp() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "volume = 400\ndelay_ms = 9000\n").unwrap();
        let (s, notice) = AudioSettings::load(dir.path());
        assert_eq!(notice, None);
        assert_eq!(s.volume, 100);
        assert_eq!(s.delay_ms, 500);
        assert_eq!(s.output, "auto");
    }

    #[test]
    fn a_corrupt_file_resets_with_a_notice_and_keeps_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "volume = [").unwrap();
        let (s, notice) = AudioSettings::load(dir.path());
        assert_eq!(s, AudioSettings::default());
        assert!(notice.unwrap().contains("reset"));
        assert!(dir.path().join("audio.toml").exists());
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join(FILE), "channels = \"9.9\"\n").unwrap();
        assert!(AudioSettings::load(other.path()).1.is_some());
    }

    #[test]
    fn steps_stop_at_the_ends() {
        let mut s = AudioSettings::default();
        s.step_volume(1);
        assert_eq!(s.volume, 100);
        for _ in 0..30 {
            s.step_volume(-1);
            s.step_delay(1);
        }
        assert_eq!((s.volume, s.delay_ms), (0, 500));
        for _ in 0..30 {
            s.step_delay(-1);
        }
        assert_eq!(s.delay_ms, -500);
        assert_eq!(delay_label(-50), "-50 ms");
        assert_eq!(delay_label(0), "None");
        assert_eq!(ChannelChoice::Auto.step(-1), ChannelChoice::Auto);
        assert_eq!(ChannelChoice::Surround71.step(1), ChannelChoice::Surround71);
        assert_eq!(ChannelChoice::Auto.step(1), ChannelChoice::Stereo);
    }

    #[test]
    fn auto_prefers_a_connected_hdmi_and_reads_its_speakers() {
        let outputs = vec![
            usb(),
            hdmi("a", "HDMI 1", false, None),
            hdmi("b", "HDMI 2", true, Some(eld(0x0f, 6))),
        ];
        let r = resolve(&AudioSettings::default(), &outputs);
        assert_eq!(r.output.as_ref().unwrap().id, "b");
        assert_eq!(r.layout, Layout::Surround51);
        assert_eq!(r.channels, 6);
        assert!(r.fallback.is_none());
        assert_eq!(r.receiver_line(), "Receiver accepts: PCM 5.1, TrueHD");
    }

    #[test]
    fn auto_without_an_eld_is_stereo() {
        let r = resolve(&AudioSettings::default(), &[usb()]);
        assert_eq!(r.channels, 2);
        assert_eq!(r.receiver_line(), "Receiver accepts: not reported");
        let none = resolve(&AudioSettings::default(), &[]);
        assert!(none.output.is_none());
        assert_eq!(none.output_name(), "System default");
        assert_eq!(none.alsa_device(), None);
    }

    #[test]
    fn a_chosen_channel_count_wins_over_the_receiver() {
        let outputs = vec![hdmi("a", "HDMI 1", true, Some(eld(0x0f, 6)))];
        let s = AudioSettings {
            channels: ChannelChoice::Surround71,
            ..AudioSettings::default()
        };
        assert_eq!(resolve(&s, &outputs).channels, 8);
        let s = AudioSettings {
            channels: ChannelChoice::Stereo,
            ..AudioSettings::default()
        };
        assert_eq!(resolve(&s, &outputs).channels, 2);
    }

    #[test]
    fn an_unplugged_choice_falls_back_and_returns() {
        let s = AudioSettings {
            output: "b".into(),
            ..AudioSettings::default()
        };
        let plugged = vec![usb(), hdmi("b", "HDMI 2", true, Some(eld(0x0f, 6)))];
        let r = resolve(&s, &plugged);
        assert_eq!(r.output.as_ref().unwrap().id, "b");
        assert!(r.fallback.is_none());

        let unplugged = vec![usb(), hdmi("b", "HDMI 2", false, None)];
        let r = resolve(&s, &unplugged);
        assert_eq!(r.output.as_ref().unwrap().id, "Device:0");
        assert_eq!(
            r.fallback.as_deref(),
            Some("HDMI 2 not connected, using Auto")
        );
        assert_eq!(s.output, "b");

        let gone = resolve(&s, &[usb()]);
        assert!(gone.fallback.unwrap().contains("missing"));

        let back = resolve(&s, &plugged);
        assert_eq!(back.output.as_ref().unwrap().id, "b");
        assert!(back.fallback.is_none());
    }

    fn desktop(raw_chosen: bool) -> Host {
        Host {
            os: Os::Linux,
            server: Some(Server::PipeWire),
            raw_chosen,
        }
    }

    fn alsa_of(outputs: &[Output], card: &str) -> String {
        outputs
            .iter()
            .find(|o| o.alsa_device.contains(&format!("CARD={card}")))
            .unwrap()
            .alsa_device
            .clone()
    }

    fn pick(output: &str) -> AudioSettings {
        AudioSettings {
            output: output.into(),
            ..AudioSettings::default()
        }
    }

    #[test]
    fn resolve_table_over_host_and_stored_output() {
        let outputs = vec![usb(), hdmi("b", "HDMI 2", true, Some(eld(0x0f, 6)))];
        let mac = Host {
            os: Os::Mac,
            server: None,
            raw_chosen: false,
        };
        let windows = Host {
            os: Os::Windows,
            server: None,
            raw_chosen: false,
        };
        let cases: Vec<(&str, Host, &str, SinkTarget, bool)> = vec![
            (
                "desktop auto",
                desktop(false),
                "auto",
                SinkTarget::SystemDefault,
                false,
            ),
            (
                "desktop system",
                desktop(false),
                "system",
                SinkTarget::SystemDefault,
                false,
            ),
            (
                "desktop stale USB:0",
                desktop(false),
                "Device:0",
                SinkTarget::SystemDefault,
                true,
            ),
            (
                "desktop named sink",
                desktop(false),
                "sink:tvb-null",
                SinkTarget::Named("tvb-null".into()),
                false,
            ),
            (
                "desktop raw this session",
                desktop(true),
                "Device:0",
                SinkTarget::Alsa(alsa_of(&outputs, "Device")),
                false,
            ),
            (
                "kiosk auto reads the receiver",
                Host::kiosk(),
                "auto",
                SinkTarget::Alsa(alsa_of(&outputs, "b")),
                false,
            ),
            (
                "kiosk system is auto",
                Host::kiosk(),
                "system",
                SinkTarget::Alsa(alsa_of(&outputs, "b")),
                false,
            ),
            (
                "kiosk stored raw",
                Host::kiosk(),
                "Device:0",
                SinkTarget::Alsa(alsa_of(&outputs, "Device")),
                false,
            ),
            (
                "mac stale raw",
                mac,
                "Device:0",
                SinkTarget::SystemDefault,
                true,
            ),
            (
                "windows auto",
                windows,
                "auto",
                SinkTarget::SystemDefault,
                false,
            ),
        ];
        for (name, host, stored, target, ignored) in cases {
            let r = resolve_on(&host, &pick(stored), &outputs);
            assert_eq!(r.target, target, "{name}");
            assert_eq!(r.ignored_raw.is_some(), ignored, "{name}");
        }
    }

    #[test]
    fn the_system_default_does_not_read_an_alsa_receiver() {
        let outputs = vec![hdmi("b", "HDMI 2", true, Some(eld(0x0f, 6)))];
        let r = resolve_on(&desktop(false), &pick("auto"), &outputs);
        assert_eq!(r.alsa_device(), None);
        assert_eq!(r.channels, 2);
        assert_eq!(r.output_name(), "System default");
    }

    #[test]
    fn passthrough_is_stored_but_ignored() {
        let outputs = vec![hdmi("a", "HDMI 1", true, Some(eld(0x0f, 6)))];
        let s = AudioSettings {
            passthrough: true,
            ..AudioSettings::default()
        };
        assert!(resolve(&s, &outputs).takes.is_empty());
    }
}
