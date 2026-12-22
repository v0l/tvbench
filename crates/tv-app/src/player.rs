#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub selected: bool,
    pub codec: Option<String>,
    pub channels: Option<u32>,
    pub default: bool,
    pub forced: bool,
    pub sdh: bool,
    pub description: bool,
    pub unavailable: Option<String>,
    pub sample_rate: Option<u32>,
    pub bitrate: Option<u32>,
    pub atmos: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecoderPick {
    pub element: String,
    pub hardware: bool,
    pub reason: Option<String>,
    pub attempts: Vec<DecoderAttempt>,
}

impl DecoderPick {
    pub fn named(element: &str, hardware: bool) -> DecoderPick {
        DecoderPick {
            element: element.to_string(),
            hardware,
            reason: None,
            attempts: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecoderAttempt {
    pub decoder: String,
    pub device: String,
    pub result: String,
    pub ok: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipelineReading {
    pub decoder: Option<DecoderPick>,
    pub decoded_size: Option<(u32, u32)>,
    pub fps: Option<f32>,
    pub dropped_frames: Option<u64>,
    pub late_frames: Option<u64>,
    pub buffer_percent: Option<i32>,
    pub average_bitrate: Option<u64>,
    pub sink_caps: Option<String>,
    pub sink_max_channels: Option<u32>,
    pub facts: Option<tv_core::scan::StreamFacts>,
    pub scan: Option<tv_core::scan::Interlace>,
    pub deinterlaced: Option<DeinterlaceReading>,
    pub presented: Option<crate::presented_player::PresentedReading>,
    pub audio_health: Option<crate::audio_health::AudioHealth>,
    pub feed: Option<crate::play_metrics::FeedReading>,
    pub shown: Option<crate::play_metrics::ShownReading>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeinterlaceReading {
    pub method: &'static str,
    pub cost_ms: Option<f32>,
    pub frame_fps: f32,
}

pub fn atmos_core_suffix(codec: &str, title: Option<&str>) -> Option<&'static str> {
    tv_core::media_policy::audio_policy::label_suffix(
        tv_core::media_policy::audio_policy::AudioCodec::classify(codec),
        title,
    )
}

impl Track {
    pub fn new(id: i64, kind: &str) -> Track {
        Track {
            id,
            kind: kind.to_string(),
            lang: None,
            title: None,
            selected: false,
            codec: None,
            channels: None,
            default: false,
            forced: false,
            sdh: false,
            description: false,
            unavailable: None,
            sample_rate: None,
            bitrate: None,
            atmos: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChapterMark {
    pub start_secs: f64,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QualityVariant {
    pub index: u32,
    pub bitrate: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Aspect {
    #[default]
    Fit,
    Fill,
    Stretch,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEvent {
    Position(f64),
    Duration(f64),
    Paused(bool),
    Tracks(Vec<Track>),
    Chapters(Vec<ChapterMark>),
    Variants(Vec<QualityVariant>, Option<u32>),
    Buffering(i32),
    Ended { finished: bool },
    Exited,
    Failed(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioReading {
    pub frames: u64,
    pub rms: f32,
    pub peak: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerCounters {
    pub frames_decoded: u64,
    pub pull_ms: f32,
    pub upload_ms: f32,
    pub queue_depth: u32,
    pub src_fps: Option<f32>,
}

pub trait Player {
    fn start(&mut self, url: &str, start_secs: u32) -> Result<(), String>;
    fn start_audio_only(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        self.start(url, start_secs)
    }
    fn audio_reading(&self) -> Option<AudioReading> {
        None
    }
    fn toggle_pause(&mut self);
    fn seek(&mut self, delta_secs: f64);
    fn set_audio(&mut self, id: i64);
    fn set_subtitle(&mut self, id: Option<i64>);
    fn stop(&mut self);
    fn poll(&mut self) -> Vec<PlayerEvent>;
    fn is_running(&self) -> bool;
    fn seek_to(&mut self, _secs: f64) {}
    fn set_volume(&mut self, _percent: u32) {}
    fn set_muted(&mut self, _muted: bool) {}
    fn set_audio_output(&mut self, _device: Option<&str>, _channels: u32) {}
    fn set_audio_target(&mut self, target: &tv_core::audio::settings::SinkTarget, channels: u32) {
        let device = match target {
            tv_core::audio::settings::SinkTarget::Alsa(d) => Some(d.as_str()),
            _ => None,
        };
        self.set_audio_output(device, channels);
    }
    fn set_audio_delay_ms(&mut self, _ms: i32) {}
    fn set_audio_preference(
        &mut self,
        _preference: tv_core::media_policy::audio_policy::OutputPreference,
    ) {
    }
    fn set_speed(&mut self, _speed: f32) {}
    fn set_refresh_hz(&mut self, _hz: f32) {}
    fn set_aspect(&mut self, _aspect: Aspect) {}
    fn set_variant(&mut self, _index: Option<u32>) {}
    fn set_colour(&mut self, _colour: Option<tv_core::colour::ColourInfo>) {}
    fn colour(&self) -> Option<tv_core::colour::ColourInfo> {
        None
    }
    fn reading(&self) -> PipelineReading {
        PipelineReading::default()
    }
    fn decode_options(
        &self,
        _need: &tv_core::media_policy::decode_attempts::StreamNeed,
    ) -> tv_core::media_policy::decode_attempts::DecodeOptions {
        tv_core::media_policy::decode_attempts::DecodeOptions::default()
    }
    fn pin_decoder(
        &mut self,
        _candidate: Option<&tv_core::media_policy::decode_attempts::DecodeCandidate>,
    ) -> Result<(), String> {
        Ok(())
    }
    fn set_deinterlace(&mut self, _settings: tv_core::deinterlace::Settings) {}
    fn counters(&self) -> PlayerCounters {
        PlayerCounters::default()
    }
    fn set_video_rect(&mut self, _rect: crate::presented_player::VideoRect) {}
    fn opened_at(&self) -> Option<std::time::Instant> {
        None
    }
    fn stream_marks(&self) -> Option<crate::zap_stages::StreamMarks> {
        None
    }
    fn video_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn embedded_subtitle(&self, _position_secs: f64) -> Option<String> {
        None
    }
}

pub const NO_ANDROID_PLAYER: &str =
    "Playback is not built into the Android app yet, browsing works";

pub struct UnavailablePlayer {
    reason: String,
    queue: Vec<PlayerEvent>,
}

impl UnavailablePlayer {
    pub fn new(reason: impl Into<String>) -> UnavailablePlayer {
        UnavailablePlayer {
            reason: reason.into(),
            queue: Vec::new(),
        }
    }
}

impl Player for UnavailablePlayer {
    fn start(&mut self, url: &str, _start_secs: u32) -> Result<(), String> {
        log::warn!(
            "playback refused for {}: {}",
            tv_core::redact::redact_url(url),
            self.reason
        );
        self.queue.push(PlayerEvent::Failed(self.reason.clone()));
        Ok(())
    }
    fn toggle_pause(&mut self) {}
    fn seek(&mut self, _delta_secs: f64) {}
    fn set_audio(&mut self, _id: i64) {}
    fn set_subtitle(&mut self, _id: Option<i64>) {}
    fn stop(&mut self) {
        self.queue.clear();
    }
    fn poll(&mut self) -> Vec<PlayerEvent> {
        std::mem::take(&mut self.queue)
    }
    fn is_running(&self) -> bool {
        false
    }
}

#[derive(Default)]
pub struct FakePlayer {
    pub started: Vec<(String, u32)>,
    pub started_audio_only: Vec<String>,
    pub queue: Vec<PlayerEvent>,
    pub running: bool,
    pub actions: Vec<String>,
    pub subtitle_cues: Vec<(f64, f64, String)>,
    pub colour: Option<tv_core::colour::ColourInfo>,
    pub reading: PipelineReading,
    pub options: tv_core::media_policy::decode_attempts::DecodeOptions,
    pub behaviours: Vec<(String, Option<String>, FakeBehaviour)>,
    pub pinned: Option<tv_core::media_policy::decode_attempts::DecodeCandidate>,
    pub pins: Vec<Option<String>>,
    pub counters: PlayerCounters,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum FakeBehaviour {
    #[default]
    Succeed,
    FailInit(String),
    FailNegotiation,
    Stall,
}

pub struct SharedFake(pub std::sync::Arc<std::sync::Mutex<FakePlayer>>);

impl Player for SharedFake {
    fn start(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        self.0.lock().unwrap().start(url, start_secs)
    }
    fn start_audio_only(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        self.0.lock().unwrap().start_audio_only(url, start_secs)
    }
    fn audio_reading(&self) -> Option<AudioReading> {
        self.0.lock().unwrap().audio_reading()
    }
    fn toggle_pause(&mut self) {
        self.0.lock().unwrap().toggle_pause()
    }
    fn seek(&mut self, d: f64) {
        self.0.lock().unwrap().seek(d)
    }
    fn set_audio(&mut self, id: i64) {
        self.0.lock().unwrap().set_audio(id)
    }
    fn set_subtitle(&mut self, id: Option<i64>) {
        self.0.lock().unwrap().set_subtitle(id)
    }
    fn stop(&mut self) {
        self.0.lock().unwrap().stop()
    }
    fn poll(&mut self) -> Vec<PlayerEvent> {
        self.0.lock().unwrap().poll()
    }
    fn is_running(&self) -> bool {
        self.0.lock().unwrap().is_running()
    }
    fn seek_to(&mut self, secs: f64) {
        self.0.lock().unwrap().seek_to(secs)
    }
    fn set_volume(&mut self, percent: u32) {
        self.0.lock().unwrap().set_volume(percent)
    }
    fn set_muted(&mut self, muted: bool) {
        self.0.lock().unwrap().set_muted(muted)
    }
    fn set_audio_output(&mut self, device: Option<&str>, channels: u32) {
        self.0.lock().unwrap().set_audio_output(device, channels)
    }
    fn set_audio_target(&mut self, target: &tv_core::audio::settings::SinkTarget, channels: u32) {
        self.0.lock().unwrap().set_audio_target(target, channels)
    }
    fn set_audio_delay_ms(&mut self, ms: i32) {
        self.0.lock().unwrap().set_audio_delay_ms(ms)
    }
    fn set_audio_preference(
        &mut self,
        preference: tv_core::media_policy::audio_policy::OutputPreference,
    ) {
        self.0.lock().unwrap().set_audio_preference(preference)
    }
    fn set_speed(&mut self, speed: f32) {
        self.0.lock().unwrap().set_speed(speed)
    }
    fn set_refresh_hz(&mut self, hz: f32) {
        self.0.lock().unwrap().actions.push(format!("refresh {hz}"));
    }
    fn set_aspect(&mut self, aspect: Aspect) {
        self.0.lock().unwrap().set_aspect(aspect)
    }
    fn set_variant(&mut self, index: Option<u32>) {
        self.0.lock().unwrap().set_variant(index)
    }
    fn set_colour(&mut self, colour: Option<tv_core::colour::ColourInfo>) {
        self.0.lock().unwrap().set_colour(colour)
    }
    fn colour(&self) -> Option<tv_core::colour::ColourInfo> {
        self.0.lock().unwrap().colour()
    }
    fn reading(&self) -> PipelineReading {
        self.0.lock().unwrap().reading()
    }
    fn decode_options(
        &self,
        need: &tv_core::media_policy::decode_attempts::StreamNeed,
    ) -> tv_core::media_policy::decode_attempts::DecodeOptions {
        self.0.lock().unwrap().decode_options(need)
    }
    fn pin_decoder(
        &mut self,
        candidate: Option<&tv_core::media_policy::decode_attempts::DecodeCandidate>,
    ) -> Result<(), String> {
        self.0.lock().unwrap().pin_decoder(candidate)
    }
    fn set_deinterlace(&mut self, settings: tv_core::deinterlace::Settings) {
        self.0.lock().unwrap().set_deinterlace(settings)
    }
    fn counters(&self) -> PlayerCounters {
        self.0.lock().unwrap().counters
    }
    fn embedded_subtitle(&self, position_secs: f64) -> Option<String> {
        self.0.lock().unwrap().embedded_subtitle(position_secs)
    }
}

impl Player for FakePlayer {
    fn start_audio_only(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        self.started_audio_only.push(url.to_string());
        self.start(url, start_secs)
    }
    fn start(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        self.started.push((url.to_string(), start_secs));
        self.running = true;
        if let Some(c) = self.pinned.as_ref().filter(|c| c.hardware) {
            let behaviour = self
                .behaviours
                .iter()
                .find(|(f, d, _)| *f == c.factory && *d == c.device.as_ref().map(|x| x.key.clone()))
                .map(|(_, _, b)| b.clone())
                .unwrap_or_default();
            match behaviour {
                FakeBehaviour::Succeed | FakeBehaviour::Stall => {}
                FakeBehaviour::FailInit(text) => self.queue.push(PlayerEvent::Failed(text)),
                FakeBehaviour::FailNegotiation => self.queue.push(PlayerEvent::Failed(
                    "Decoder initialization failed: not-negotiated".into(),
                )),
            }
        }
        Ok(())
    }
    fn toggle_pause(&mut self) {
        self.actions.push("pause".into());
    }
    fn seek(&mut self, d: f64) {
        self.actions.push(format!("seek {d}"));
    }
    fn set_audio(&mut self, id: i64) {
        self.actions.push(format!("audio {id}"));
    }
    fn set_subtitle(&mut self, id: Option<i64>) {
        self.actions.push(format!("sub {id:?}"));
    }
    fn stop(&mut self) {
        self.running = false;
        self.actions.push("stop".into());
    }
    fn poll(&mut self) -> Vec<PlayerEvent> {
        let out = std::mem::take(&mut self.queue);
        if out.iter().any(|e| {
            matches!(
                e,
                PlayerEvent::Ended { .. } | PlayerEvent::Exited | PlayerEvent::Failed(_)
            )
        }) {
            self.running = false;
        }
        out
    }
    fn is_running(&self) -> bool {
        self.running
    }
    fn seek_to(&mut self, secs: f64) {
        self.actions.push(format!("seek_to {secs}"));
    }
    fn set_volume(&mut self, percent: u32) {
        self.actions.push(format!("volume {percent}"));
    }
    fn set_muted(&mut self, muted: bool) {
        self.actions.push(format!("muted {muted}"));
    }
    fn set_audio_output(&mut self, device: Option<&str>, channels: u32) {
        self.actions
            .push(format!("audio_output {device:?} {channels}"));
    }
    fn set_audio_delay_ms(&mut self, ms: i32) {
        self.actions.push(format!("audio_delay {ms}"));
    }
    fn set_audio_preference(
        &mut self,
        preference: tv_core::media_policy::audio_policy::OutputPreference,
    ) {
        self.actions
            .push(format!("audio_preference {}", preference.label()));
    }
    fn set_speed(&mut self, speed: f32) {
        self.actions.push(format!("speed {speed}"));
    }
    fn set_aspect(&mut self, aspect: Aspect) {
        self.actions.push(format!("aspect {aspect:?}"));
    }
    fn set_variant(&mut self, index: Option<u32>) {
        self.actions.push(format!("variant {index:?}"));
    }
    fn set_colour(&mut self, colour: Option<tv_core::colour::ColourInfo>) {
        self.colour = colour;
    }
    fn colour(&self) -> Option<tv_core::colour::ColourInfo> {
        self.colour
    }
    fn reading(&self) -> PipelineReading {
        self.reading.clone()
    }
    fn decode_options(
        &self,
        _need: &tv_core::media_policy::decode_attempts::StreamNeed,
    ) -> tv_core::media_policy::decode_attempts::DecodeOptions {
        self.options.clone()
    }
    fn pin_decoder(
        &mut self,
        candidate: Option<&tv_core::media_policy::decode_attempts::DecodeCandidate>,
    ) -> Result<(), String> {
        self.pins.push(candidate.map(|c| c.name()));
        self.pinned = candidate.cloned();
        Ok(())
    }
    fn set_deinterlace(&mut self, settings: tv_core::deinterlace::Settings) {
        self.actions.push(format!("deinterlace {settings:?}"));
    }
    fn embedded_subtitle(&self, position_secs: f64) -> Option<String> {
        self.subtitle_cues
            .iter()
            .find(|(s, e, _)| position_secs >= *s && position_secs < *e)
            .map(|(_, _, t)| t.clone())
    }
}
