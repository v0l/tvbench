use std::path::PathBuf;
use std::sync::Arc;

use tv_core::audio::outputs::{AudioOutputs, Output, ProcOutputs};
use tv_core::audio::settings::{
    AudioSettings, ChannelChoice, DELAY_LIMIT_MS, Resolved, delay_label, resolve,
};
use tv_core::badges::Bitstream;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Output,
    Channels,
    Volume,
    Mute,
    Delay,
    Receiver,
    Passthrough,
}

pub const ROWS: [Row; 7] = [
    Row::Output,
    Row::Channels,
    Row::Volume,
    Row::Mute,
    Row::Delay,
    Row::Receiver,
    Row::Passthrough,
];

impl Row {
    pub fn label(self) -> &'static str {
        match self {
            Row::Output => "Audio output",
            Row::Channels => "Speakers",
            Row::Volume => "Volume",
            Row::Mute => "Mute",
            Row::Delay => "Audio delay",
            Row::Receiver => "Receiver",
            Row::Passthrough => "Passthrough",
        }
    }
}

const VALUE_CHARS: usize = 20;

fn short_name(name: &str) -> String {
    if name.chars().count() <= VALUE_CHARS {
        return name.to_string();
    }
    let cut: String = name.chars().take(VALUE_CHARS - 3).collect();
    format!("{}...", cut.trim_end())
}

pub struct AudioControl {
    pub settings: AudioSettings,
    outputs: Arc<dyn AudioOutputs>,
    pub list: Vec<Output>,
    pub resolved: Resolved,
    pub notice: Option<String>,
    dir: Option<PathBuf>,
    announced: Option<String>,
    forced: Option<(u32, Vec<Bitstream>)>,
}

impl AudioControl {
    pub fn new(outputs: Arc<dyn AudioOutputs>) -> AudioControl {
        let settings = AudioSettings::default();
        let list = outputs.list();
        let resolved = resolve(&settings, &list);
        AudioControl {
            settings,
            outputs,
            list,
            resolved,
            notice: None,
            dir: None,
            announced: None,
            forced: None,
        }
    }

    pub fn force(&mut self, channels: u32, takes: Vec<Bitstream>) {
        self.forced = Some((channels, takes));
    }

    pub fn system() -> AudioControl {
        AudioControl::new(Arc::new(ProcOutputs::system()))
    }

    pub fn empty() -> AudioControl {
        AudioControl::new(Arc::new(tv_core::audio::outputs::FakeOutputs::default()))
    }

    pub fn load_from(&mut self, dir: &std::path::Path) {
        let (settings, notice) = AudioSettings::load(dir);
        self.settings = settings;
        self.notice = notice;
        self.dir = Some(dir.to_path_buf());
        self.refresh();
    }

    pub fn persist_to(&mut self, dir: &std::path::Path) {
        self.dir = Some(dir.to_path_buf());
    }

    pub fn save(&self) {
        if let Some(dir) = &self.dir {
            let _ = self.settings.save(dir);
        }
    }

    pub fn refresh(&mut self) -> Option<String> {
        self.list = self.outputs.list();
        self.resolved = resolve(&self.settings, &self.list);
        match &self.resolved.fallback {
            Some(f) if self.announced.as_ref() != Some(f) => {
                self.announced = Some(f.clone());
                Some(f.clone())
            }
            None => {
                self.announced = None;
                None
            }
            _ => None,
        }
    }

    pub fn value(&self, row: Row) -> String {
        match row {
            Row::Output => self.output_label(),
            Row::Channels => match self.settings.channels {
                ChannelChoice::Auto => format!("Auto, {}", self.resolved.layout.label()),
                c => c.label().to_string(),
            },
            Row::Volume => self.volume_label(),
            Row::Mute => if self.settings.mute { "On" } else { "Off" }.to_string(),
            Row::Delay => delay_label(self.settings.delay_ms),
            Row::Receiver => match &self.resolved.eld {
                Some(e) if !e.monitor_name.is_empty() => short_name(&e.monitor_name),
                Some(_) => "Connected".to_string(),
                None => "Not reported".to_string(),
            },
            Row::Passthrough => if self.settings.passthrough {
                "On"
            } else {
                "Off"
            }
            .to_string(),
        }
    }

    pub fn hint(&self, row: Row) -> String {
        match row {
            Row::Output => self.output_hint(),
            Row::Channels => "What the box mixes down to. Auto reads the receiver".to_string(),
            Row::Volume => "Left and right change it in steps of 5 percent".to_string(),
            Row::Mute => "Silences the box, the TV volume is not touched".to_string(),
            Row::Delay => "Left and right move the sound by 50 ms, plus is later".to_string(),
            Row::Receiver => self.resolved.receiver_line(),
            Row::Passthrough => "Not available yet, the box always decodes to PCM".to_string(),
        }
    }

    pub fn greyed(row: Row) -> bool {
        row == Row::Passthrough
    }

    pub fn volume_label(&self) -> String {
        if self.settings.mute {
            format!("{} percent, muted", self.settings.volume)
        } else {
            format!("{} percent", self.settings.volume)
        }
    }

    pub fn adjust(&mut self, row: Row, dir: i32) -> bool {
        let before = self.settings.clone();
        match row {
            Row::Output => self.step_output(dir),
            Row::Channels => self.settings.channels = self.settings.channels.step(dir),
            Row::Volume => self.settings.step_volume(dir),
            Row::Mute => self.settings.mute = !self.settings.mute,
            Row::Delay => self.settings.step_delay(dir),
            Row::Receiver | Row::Passthrough => {}
        }
        self.refresh();
        self.settings != before
    }

    pub fn cycle(&mut self, row: Row) -> bool {
        match row {
            Row::Channels if self.settings.channels == ChannelChoice::Surround71 => {
                self.settings.channels = ChannelChoice::Auto;
                self.refresh();
                true
            }
            Row::Volume if self.settings.volume >= 100 => {
                self.settings.volume = 0;
                true
            }
            Row::Delay if self.settings.delay_ms >= DELAY_LIMIT_MS => {
                self.settings.delay_ms = -DELAY_LIMIT_MS;
                true
            }
            _ => self.adjust(row, 1),
        }
    }

    pub fn max_channels(&self) -> u32 {
        self.forced.as_ref().map_or(self.resolved.channels, |f| f.0)
    }

    pub fn takes(&self) -> Vec<Bitstream> {
        self.forced
            .as_ref()
            .map_or_else(|| self.resolved.takes.clone(), |f| f.1.clone())
    }

    pub fn sink_caps(&self) -> crate::media_policy::audio_policy::SinkCaps {
        crate::media_policy::audio_policy::SinkCaps::pcm(self.max_channels())
    }

    pub fn output_label(&self) -> String {
        if self.settings.output == tv_core::audio::settings::AUTO {
            format!("Auto, {}", self.resolved.output_name())
        } else {
            self.resolved.output_name()
        }
    }

    pub fn output_hint(&self) -> String {
        let detail = self
            .resolved
            .output
            .as_ref()
            .map(|o| o.detail())
            .unwrap_or_default();
        let mut parts = Vec::new();
        if let Some(f) = &self.resolved.fallback {
            parts.push(f.clone());
        } else if !detail.is_empty() {
            parts.push(detail);
        }
        if parts.is_empty() {
            "Left and right pick the output".to_string()
        } else {
            parts.join(". ")
        }
    }

    pub fn step_output(&mut self, dir: i32) {
        let mut ids = vec![tv_core::audio::settings::AUTO.to_string()];
        ids.extend(self.list.iter().map(|o| o.id.clone()));
        let at = ids
            .iter()
            .position(|i| *i == self.settings.output)
            .unwrap_or(0) as i32;
        let next = (at + dir).rem_euclid(ids.len() as i32) as usize;
        self.settings.output = ids[next].clone();
        self.refresh();
    }

    pub fn apply(&self, player: &mut dyn crate::player::Player) {
        player.set_audio_output(self.resolved.alsa_device(), self.resolved.channels);
        player.set_volume(self.settings.volume);
        player.set_muted(self.settings.mute);
        player.set_audio_delay_ms(self.settings.delay_ms);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_monitor_names_are_cut_to_fit_the_value_pill() {
        assert_eq!(super::short_name("LG TV"), "LG TV");
        let cut = super::short_name("Living room receiver with a long name");
        assert!(cut.chars().count() <= super::VALUE_CHARS, "{cut}");
        assert!(cut.ends_with("..."));
    }

    use super::*;
    use tv_core::audio::outputs::{FakeOutputs, Kind};
    use tv_core::audio::settings::ChannelChoice;

    fn hdmi(connected: bool) -> Output {
        Output {
            id: "vc4hdmi0:0".into(),
            name: "HDMI 1".into(),
            kind: Kind::Hdmi,
            alsa_device: "hw:CARD=vc4hdmi0,DEV=0".into(),
            connected: Some(connected),
            eld: None,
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
    fn output_steps_through_auto_and_every_device_and_wraps() {
        let mut c = AudioControl::new(Arc::new(FakeOutputs::new(vec![usb(), hdmi(true)])));
        assert_eq!(c.settings.output, "auto");
        c.step_output(1);
        assert_eq!(c.settings.output, "Device:0");
        c.step_output(1);
        assert_eq!(c.settings.output, "vc4hdmi0:0");
        c.step_output(1);
        assert_eq!(c.settings.output, "auto");
        c.step_output(-1);
        assert_eq!(c.settings.output, "vc4hdmi0:0");
    }

    #[test]
    fn unplugging_announces_once_and_replugging_restores() {
        let fake = Arc::new(FakeOutputs::new(vec![usb(), hdmi(true)]));
        let mut c = AudioControl::new(fake.clone());
        c.settings.output = "vc4hdmi0:0".into();
        assert_eq!(c.refresh(), None);
        fake.set(vec![usb(), hdmi(false)]);
        let msg = c.refresh().unwrap();
        assert!(msg.contains("HDMI 1 not connected"));
        assert_eq!(c.refresh(), None);
        assert_eq!(c.resolved.output.as_ref().unwrap().id, "Device:0");
        assert_eq!(c.settings.output, "vc4hdmi0:0");
        fake.set(vec![usb(), hdmi(true)]);
        assert_eq!(c.refresh(), None);
        assert_eq!(c.resolved.output.as_ref().unwrap().id, "vc4hdmi0:0");
    }

    #[test]
    fn the_channel_choice_changes_which_track_wins() {
        use crate::media_policy::audio_policy::{AudioCodec, TrackDesc, choose_track};
        let mut c = AudioControl::new(Arc::new(FakeOutputs::new(vec![usb()])));
        let tracks = vec![
            TrackDesc {
                index: 0,
                codec: AudioCodec::Aac,
                channels: 2,
                language: Some("eng".into()),
                default: false,
            },
            TrackDesc {
                index: 1,
                codec: AudioCodec::Ac3,
                channels: 6,
                language: Some("eng".into()),
                default: false,
            },
        ];
        let has = |_: AudioCodec| true;
        c.settings.channels = ChannelChoice::Stereo;
        assert_eq!(
            choose_track(&tracks, &c.sink_caps(), Some("eng"), &has),
            Some(0)
        );
        c.settings.channels = ChannelChoice::Surround51;
        c.refresh();
        assert_eq!(
            choose_track(&tracks, &c.sink_caps(), Some("eng"), &has),
            Some(1)
        );
    }

    #[test]
    fn apply_sends_every_setting_to_the_player() {
        let mut c = AudioControl::new(Arc::new(FakeOutputs::new(vec![usb()])));
        c.settings.volume = 35;
        c.settings.mute = true;
        c.settings.delay_ms = -100;
        c.refresh();
        let mut p = crate::player::FakePlayer::default();
        c.apply(&mut p);
        assert_eq!(
            p.actions,
            vec![
                "audio_output Some(\"hw:CARD=Device,DEV=0\") 2",
                "volume 35",
                "muted true",
                "audio_delay -100",
            ]
        );
    }
}
