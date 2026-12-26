use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lumina_video_core::audio_outlook::AudioAbility;
use lumina_video_core::audio_policy::OutputPreference;
use lumina_video_core::media_names::channel_layout;
use tv_core::audio::host::Host;
use tv_core::audio::outputs::{AudioOutputs, Output, ProcOutputs};
use tv_core::audio::settings::{
    AudioSettings, ChannelChoice, DELAY_LIMIT_MS, Resolved, SINK_PREFIX, SinkTarget, delay_label,
    resolve_on,
};

use crate::audio_outlook::{AbilityReader, no_reader};
use crate::jobs::Job;

const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const PREFERENCE_KEY: &str = "audio_output_preference";
const LANGUAGE_KEY: &str = "audio_language";
pub const LANGUAGE_AUTO: &str = "auto";

pub fn language_choices() -> Vec<(&'static str, &'static str)> {
    let mut all = vec![(LANGUAGE_AUTO, "Auto")];
    all.extend(lumina_video_core::media_info::spoken_languages());
    all
}

fn system_language() -> Option<String> {
    lumina_video_core::media_info::normalize_language(&crate::data::locale_tag())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SinkInfo {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerState {
    pub sinks: Vec<SinkInfo>,
    pub default_sink: Option<String>,
    pub unread: Option<String>,
}

impl ServerState {
    pub fn default_description(&self) -> Option<String> {
        let name = self.default_sink.as_ref()?;
        self.description_of(name)
    }

    pub fn description_of(&self, name: &str) -> Option<String> {
        self.sinks
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.description.clone())
    }
}

pub trait SoundServer: Send + Sync {
    fn state(&self) -> ServerState;
}

pub struct DeviceOutputs;

impl SoundServer for DeviceOutputs {
    fn state(&self) -> ServerState {
        match lumina_video_core::device_report::audio_outputs() {
            Ok(devices) => ServerState {
                default_sink: devices.iter().find(|d| d.is_default).map(|d| d.id.clone()),
                sinks: devices
                    .into_iter()
                    .map(|d| SinkInfo {
                        name: d.id,
                        description: d.name,
                    })
                    .collect(),
                unread: None,
            },
            Err(why) => ServerState {
                unread: Some(why.reason()),
                ..Default::default()
            },
        }
    }
}

#[derive(Default)]
pub struct FakeServer {
    state: Mutex<ServerState>,
}

impl FakeServer {
    pub fn new(state: ServerState) -> FakeServer {
        FakeServer {
            state: Mutex::new(state),
        }
    }
}

impl SoundServer for FakeServer {
    fn state(&self) -> ServerState {
        self.state.lock().unwrap().clone()
    }
}

type Tester = Arc<dyn Fn(&SinkTarget, i32) -> Result<(), String> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Output,
    TestSound,
    Channels,
    Volume,
    Mute,
    Delay,
    Receiver,
    Passthrough,
    Preference,
    Language,
}

pub const ROWS: [Row; 10] = [
    Row::Output,
    Row::TestSound,
    Row::Channels,
    Row::Volume,
    Row::Mute,
    Row::Delay,
    Row::Receiver,
    Row::Passthrough,
    Row::Preference,
    Row::Language,
];

impl Row {
    pub fn label(self) -> &'static str {
        match self {
            Row::Output => "Audio output",
            Row::TestSound => "Test sound",
            Row::Channels => "Speakers",
            Row::Volume => "Volume",
            Row::Mute => "Mute",
            Row::Delay => "Audio delay",
            Row::Receiver => "Receiver",
            Row::Passthrough => "Passthrough",
            Row::Preference => "Audio output preference",
            Row::Language => "Audio language",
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
    pub preference: OutputPreference,
    pub language: String,
    outputs: Arc<dyn AudioOutputs>,
    pub list: Vec<Output>,
    pub resolved: Resolved,
    pub notice: Option<String>,
    pub host: Host,
    server: Arc<dyn SoundServer>,
    pub server_state: ServerState,
    tester: Tester,
    test_result: Arc<Mutex<Option<Result<(), String>>>>,
    pub last_test: Option<Result<(), String>>,
    dir: Option<PathBuf>,
    announced: Option<String>,
    reader: AbilityReader,
    reading: Option<Job<Result<AudioAbility, String>>>,
    read_again: bool,
    ability: Option<Result<AudioAbility, String>>,
    revision: u64,
}

fn real_tester() -> Tester {
    Arc::new(|target, _delay| {
        use lumina_video_core::output_choice::OutputChoice;
        use tv_core::audio::settings::SinkTarget;
        let choice = match target {
            SinkTarget::SystemDefault | SinkTarget::Unset => OutputChoice::Default,
            SinkTarget::Named(n) => OutputChoice::Named(n.clone()),
            SinkTarget::Alsa(d) => OutputChoice::Alsa(d.clone()),
        };
        lumina_video_core::device_report::test_tone(
            &choice,
            Some(&crate::config::audio_buffer_history_file(
                &crate::config::config_dir(),
            )),
        )
    })
}

fn capitalised(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

fn real_server() -> Arc<dyn SoundServer> {
    Arc::new(DeviceOutputs)
}

impl AudioControl {
    pub fn new(outputs: Arc<dyn AudioOutputs>) -> AudioControl {
        AudioControl::with_host(outputs, Host::kiosk(), Arc::new(FakeServer::default()))
    }

    pub fn with_host(
        outputs: Arc<dyn AudioOutputs>,
        host: Host,
        server: Arc<dyn SoundServer>,
    ) -> AudioControl {
        let settings = AudioSettings::default();
        let list = outputs.list();
        let server_state = server.state();
        let resolved = resolve_on(&host, &settings, &list);
        AudioControl {
            settings,
            preference: OutputPreference::default(),
            language: LANGUAGE_AUTO.to_string(),
            outputs,
            list,
            resolved,
            notice: None,
            host,
            server,
            server_state,
            tester: real_tester(),
            test_result: Arc::new(Mutex::new(None)),
            last_test: None,
            dir: None,
            announced: None,
            reader: no_reader(),
            reading: None,
            read_again: false,
            ability: None,
            revision: 0,
        }
    }

    pub fn set_tester(
        &mut self,
        tester: impl Fn(&SinkTarget, i32) -> Result<(), String> + Send + Sync + 'static,
    ) {
        self.tester = Arc::new(tester);
    }

    pub fn use_reader(&mut self, reader: AbilityReader) {
        self.reader = reader;
        self.read_ability();
    }

    pub fn reader(&self) -> AbilityReader {
        self.reader.clone()
    }

    pub fn read_ability(&mut self) {
        if self.reading.is_some() {
            self.read_again = true;
            return;
        }
        let reader = self.reader.clone();
        let limit = self.speaker_limit();
        self.reading = Some(Job::spawn(READ_TIMEOUT, move |_| reader(limit)));
    }

    pub fn poll_ability(&mut self) {
        let Some(job) = &mut self.reading else {
            return;
        };
        let got = job.poll();
        if got.is_none() && job.is_pending() {
            return;
        }
        self.reading = None;
        let got = got.unwrap_or_else(|| Err("the reading stopped before it finished".into()));
        if let Err(why) = &got {
            log::info!("audio output not read: {why}");
        }
        self.ability = Some(got);
        self.revision += 1;
        if std::mem::take(&mut self.read_again) {
            self.read_ability();
        }
    }

    pub fn ability(&self) -> Option<&AudioAbility> {
        self.ability.as_ref()?.as_ref().ok()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn speaker_limit(&self) -> Option<u32> {
        self.settings.channels.limit()
    }

    pub fn system() -> AudioControl {
        let host = Host::detect();
        let server: Arc<dyn SoundServer> = if host.server.is_some() {
            real_server()
        } else {
            Arc::new(FakeServer::default())
        };
        AudioControl::with_host(Arc::new(ProcOutputs::system()), host, server)
    }

    pub fn empty() -> AudioControl {
        AudioControl::new(Arc::new(tv_core::audio::outputs::FakeOutputs::default()))
    }

    pub fn load_from(&mut self, dir: &std::path::Path) {
        let (settings, notice) = AudioSettings::load(dir);
        self.settings = settings;
        self.load_preference(dir);
        self.notice = notice;
        self.dir = Some(dir.to_path_buf());
        self.refresh_server();
        self.refresh();
        if let Some(raw) = &self.resolved.ignored_raw {
            let note = format!("Playing through the system default, stored output {raw} ignored");
            self.notice = Some(
                self.notice
                    .take()
                    .map_or(note.clone(), |n| format!("{n}. {note}")),
            );
        }
    }

    pub fn load_preference(&mut self, dir: &std::path::Path) {
        self.preference = tv_core::store::settings_json::<String>(dir, PREFERENCE_KEY)
            .and_then(|l| OutputPreference::from_label(&l))
            .unwrap_or_default();
        self.language = tv_core::store::settings_json::<String>(dir, LANGUAGE_KEY)
            .filter(|code| language_choices().iter().any(|(c, _)| c == code))
            .unwrap_or_else(|| LANGUAGE_AUTO.to_string());
        self.tell_the_player_the_language();
    }

    pub fn wanted_language(&self) -> Option<String> {
        if self.language == LANGUAGE_AUTO {
            system_language()
        } else {
            Some(self.language.clone())
        }
    }

    pub fn language_index(&self) -> usize {
        language_choices()
            .iter()
            .position(|(code, _)| *code == self.language)
            .unwrap_or(0)
    }

    pub fn set_language_index(&mut self, index: usize) {
        let choices = language_choices();
        let (code, _) = choices.get(index).copied().unwrap_or(choices[0]);
        self.language = code.to_string();
        self.tell_the_player_the_language();
    }

    fn tell_the_player_the_language(&self) {
        lumina_video_core::audio_policy::prefer_language(self.wanted_language().as_deref());
    }

    pub fn refresh_server(&mut self) {
        self.server_state = self.server.state();
    }

    pub fn test_sound(&mut self) {
        let tester = self.tester.clone();
        let target = self.resolved.target.clone();
        let delay = self.settings.delay_ms;
        let slot = self.test_result.clone();
        self.last_test = None;
        std::thread::spawn(move || {
            let r = tester(&target, delay);
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            crate::wake::notify();
        });
    }

    pub fn poll_test(&mut self) -> Option<Result<(), String>> {
        let r = self
            .test_result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()?;
        self.last_test = Some(r.clone());
        Some(r)
    }

    pub fn persist_to(&mut self, dir: &std::path::Path) {
        self.dir = Some(dir.to_path_buf());
    }

    pub fn save(&self) {
        if let Some(dir) = &self.dir
            && let Err(e) = self.settings.save(dir)
        {
            log::warn!("audio settings not saved: {e}");
        }
        if let Some(dir) = &self.dir {
            let _ = tv_core::store::save_setting(dir, PREFERENCE_KEY, &self.preference.label());
            let _ = tv_core::store::save_setting(dir, LANGUAGE_KEY, &self.language);
        }
    }

    pub fn refresh(&mut self) -> Option<String> {
        self.list = self.outputs.list();
        self.resolved = resolve_on(&self.host, &self.settings, &self.list);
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
            Row::TestSound => match &self.last_test {
                None => "Play".to_string(),
                Some(Ok(())) => "Played".to_string(),
                Some(Err(_)) => "Failed".to_string(),
            },
            Row::Channels => match self.settings.channels {
                ChannelChoice::Auto => match self.ability() {
                    Some(a) => format!("Auto, {}", channel_layout(a.pcm_channels())),
                    None => "Auto".to_string(),
                },
                c => c.label().to_string(),
            },
            Row::Volume => self.volume_label(),
            Row::Mute => if self.settings.mute { "On" } else { "Off" }.to_string(),
            Row::Delay => delay_label(self.settings.delay_ms),
            Row::Receiver => match (
                self.ability().and_then(|a| a.receiver()),
                &self.resolved.eld,
            ) {
                (Some(Ok(r)), _) => short_name(&r.name),
                (Some(Err(_)), _) => "Not reported".to_string(),
                (None, Some(e)) if !e.monitor_name.is_empty() => short_name(&e.monitor_name),
                (None, Some(_)) => "Connected".to_string(),
                (None, None) => "Not reported".to_string(),
            },
            Row::Passthrough => match self.ability() {
                None => "Not read",
                Some(a)
                    if a.bitstreams(self.preference)
                        .iter()
                        .any(|v| v.refusal.is_none()) =>
                {
                    "Available"
                }
                Some(_) => "Not possible",
            }
            .to_string(),
            Row::Preference => self.preference.label().to_string(),
            Row::Language => language_choices()[self.language_index()].1.to_string(),
        }
    }

    pub fn hint(&self, row: Row) -> String {
        match row {
            Row::Output => self.output_hint(),
            Row::TestSound => match &self.last_test {
                None => "Plays a one second tone through the chosen output".to_string(),
                Some(Ok(())) => "You should hear a tone".to_string(),
                Some(Err(e)) => format!("The output did not open: {e}"),
            },
            Row::Channels => match self.ability() {
                Some(a) => format!(
                    "The most channels the box mixes to. Decoded sound leaves as {} now",
                    channel_layout(a.pcm_channels())
                ),
                None => "The most channels the box mixes to".to_string(),
            },
            Row::Volume => "Left and right change it in steps of 5 percent".to_string(),
            Row::Mute => "Silences the box, the TV volume is not touched".to_string(),
            Row::Delay => "Left and right move the sound by 50 ms, plus is later".to_string(),
            Row::Receiver => match self.ability().and_then(|a| a.receiver()) {
                Some(Ok(r)) if r.formats.is_empty() => {
                    "Receiver accepts: decoded sound only".to_string()
                }
                Some(Ok(r)) => format!("Receiver accepts: {}", r.formats.join(", ")),
                Some(Err(why)) => format!("Receiver accepts: not reported ({why})"),
                None => self.resolved.receiver_line(),
            },
            Row::Passthrough => self.passthrough_line(),
            Row::Preference => {
                "Auto sends the original sound. Other sound on that card stops during a bitstream"
                    .to_string()
            }
            Row::Language => match (self.language == LANGUAGE_AUTO, self.wanted_language()) {
                (true, Some(code)) => format!(
                    "Auto follows the system language, {}",
                    lumina_video_core::media_info::language_name(&code).unwrap_or("not named")
                ),
                (true, None) => "Auto keeps the language each stream starts with".to_string(),
                (false, _) => "Played first when a stream has it".to_string(),
            },
        }
    }

    pub fn passthrough_line(&self) -> String {
        let ability = match &self.ability {
            None => return "The audio output is not read yet".to_string(),
            Some(Err(why)) => return format!("The audio output could not be read, {why}"),
            Some(Ok(ability)) => ability,
        };
        let (sent, refused): (Vec<_>, Vec<_>) = ability
            .bitstreams(self.preference)
            .into_iter()
            .partition(|v| v.refusal.is_none());
        let names = |list: &[lumina_video_core::audio_outlook::BitstreamVerdict]| {
            list.iter()
                .map(|v| v.codec.display())
                .collect::<Vec<_>>()
                .join(", ")
        };
        if sent.is_empty() {
            let why = refused.into_iter().find_map(|v| v.refusal);
            return why.map_or_else(String::new, |w| crate::playback_options::sentence(&w));
        }
        if self.preference == OutputPreference::PreferPcm {
            return format!(
                "Decoded sound comes first, can be passed through: {}",
                names(&sent)
            );
        }
        let mut line = format!("Passed through: {}", names(&sent));
        if !refused.is_empty() {
            line.push_str(&format!(". Not passed through: {}", names(&refused)));
        }
        line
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
            Row::Preference => {
                let n = OutputPreference::ALL.len() as i32;
                let i = (self.preference.index() as i32 + dir).rem_euclid(n);
                self.preference = OutputPreference::from_index(i as usize);
                return true;
            }
            Row::Language => {
                let n = language_choices().len() as i32;
                self.set_language_index((self.language_index() as i32 + dir).rem_euclid(n) as usize);
                return true;
            }
            Row::Receiver | Row::Passthrough | Row::TestSound => {}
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

    pub fn summary(&self) -> String {
        let output = match &self.resolved.target {
            SinkTarget::Named(n) => self
                .server_state
                .description_of(n)
                .unwrap_or_else(|| n.clone()),
            SinkTarget::SystemDefault => "System default".to_string(),
            _ => self.resolved.output_name(),
        };
        match self.ability() {
            Some(a) => format!(
                "{}, {}",
                short_name(&output),
                channel_layout(a.pcm_channels())
            ),
            None => short_name(&output),
        }
    }

    pub fn output_label(&self) -> String {
        if self.host.uses_system_default() {
            return self.system_label();
        }
        if self.settings.output == tv_core::audio::settings::AUTO {
            format!("Auto, {}", self.resolved.output_name())
        } else {
            self.resolved.output_name()
        }
    }

    fn system_label(&self) -> String {
        if self.resolved.alsa_device().is_some() {
            return format!("{} (direct)", self.resolved.output_name());
        }
        match &self.resolved.target {
            SinkTarget::Named(n) => self
                .server_state
                .description_of(n)
                .unwrap_or_else(|| n.clone()),
            _ => match self.server_state.default_description() {
                Some(d) => format!("System default, {d}"),
                None => "System default".to_string(),
            },
        }
    }

    pub fn warning(&self) -> Option<&'static str> {
        (self.host.uses_system_default() && self.resolved.alsa_device().is_some())
            .then_some("Direct ALSA, bypasses the sound server")
    }

    pub fn server_label(&self) -> String {
        match self.host.server {
            Some(s) => format!("{} sound server", s.name()),
            None => "Direct ALSA".to_string(),
        }
    }

    pub fn output_hint(&self) -> String {
        if let Some(why) = &self.server_state.unread {
            return capitalised(why);
        }
        if self.host.uses_system_default() {
            if let Some(w) = self.warning() {
                return w.to_string();
            }
            return match &self.resolved.ignored_raw {
                Some(raw) => format!(
                    "Stored output {raw} is a direct ALSA device and is ignored. Left and right pick the output"
                ),
                None => format!("{}. Left and right pick the output", self.server_label()),
            };
        }
        self.alsa_hint()
    }

    fn alsa_hint(&self) -> String {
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

    pub fn output_choices(&self) -> Vec<String> {
        let mut ids = vec![tv_core::audio::settings::AUTO.to_string()];
        if self.host.uses_system_default() {
            ids.extend(
                self.server_state
                    .sinks
                    .iter()
                    .map(|s| format!("{SINK_PREFIX}{}", s.name)),
            );
            if self.host.os == tv_core::audio::host::Os::Linux {
                ids.extend(self.list.iter().map(|o| o.id.clone()));
            }
        } else {
            ids.extend(self.list.iter().map(|o| o.id.clone()));
        }
        ids
    }

    pub fn output_choice_labels(&self) -> Vec<String> {
        self.output_choices()
            .iter()
            .map(|id| {
                if id == tv_core::audio::settings::AUTO {
                    "Auto".to_string()
                } else if let Some(name) = id.strip_prefix(SINK_PREFIX) {
                    self.server_state
                        .description_of(name)
                        .unwrap_or_else(|| name.to_string())
                } else {
                    self.list
                        .iter()
                        .find(|o| &o.id == id)
                        .map(|o| o.name.clone())
                        .unwrap_or_else(|| id.clone())
                }
            })
            .collect()
    }

    pub fn output_choice_index(&self) -> usize {
        let current = if self.settings.output == tv_core::audio::settings::SYSTEM_DEFAULT {
            tv_core::audio::settings::AUTO
        } else {
            self.settings.output.as_str()
        };
        self.output_choices()
            .iter()
            .position(|i| i == current)
            .unwrap_or(0)
    }

    pub fn choose_output(&mut self, index: usize) {
        let ids = self.output_choices();
        let Some(id) = ids.get(index) else {
            return;
        };
        self.settings.output = id.clone();
        self.host.raw_chosen = !id.starts_with(SINK_PREFIX) && id != tv_core::audio::settings::AUTO;
        self.refresh();
    }

    pub fn step_output(&mut self, dir: i32) {
        let ids = self.output_choices();
        let at = self.output_choice_index() as i32;
        let next = (at + dir).rem_euclid(ids.len() as i32) as usize;
        self.choose_output(next);
    }

    pub fn apply(&self, player: &mut dyn crate::player::Player) {
        player.set_audio_target(&self.resolved.target);
        player.set_volume(self.settings.volume);
        player.set_muted(self.settings.mute);
        player.set_audio_delay_ms(self.settings.delay_ms);
        player.set_audio_preference(self.preference);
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
    fn a_reading_asked_for_while_one_runs_is_done_again_with_the_new_speaker_limit() {
        let mut c = AudioControl::new(Arc::new(FakeOutputs::new(vec![usb()])));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        c.use_reader(Arc::new(move |limit| {
            seen.lock().unwrap().push(limit);
            Err("nothing here".into())
        }));
        c.settings.channels = ChannelChoice::Stereo;
        c.read_ability();
        while c.revision() < 2 {
            c.poll_ability();
            std::thread::yield_now();
        }
        assert_eq!(*asked.lock().unwrap(), [None, Some(2)]);
        assert!(c.passthrough_line().contains("nothing here"));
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
                "audio_output Some(\"hw:CARD=Device,DEV=0\")",
                "volume 35",
                "muted true",
                "audio_delay -100",
                "audio_preference Auto",
            ]
        );
    }
}
