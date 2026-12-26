use lumina_video_core::player_api::{
    Aspect, AudioReading, PipelineReading, PlayerCounters, PlayerEvent, VideoRect,
};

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
    fn set_audio_output(&mut self, _device: Option<&str>) {}
    fn set_audio_target(&mut self, target: &tv_core::audio::settings::SinkTarget) {
        let device = match target {
            tv_core::audio::settings::SinkTarget::Alsa(d) => Some(d.as_str()),
            _ => None,
        };
        self.set_audio_output(device);
    }
    fn set_audio_delay_ms(&mut self, _ms: i32) {}
    fn set_audio_preference(
        &mut self,
        _preference: lumina_video_core::audio_policy::OutputPreference,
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
        _need: &lumina_video_core::decode_attempts::StreamNeed,
    ) -> lumina_video_core::decode_attempts::DecodeOptions {
        lumina_video_core::decode_attempts::DecodeOptions::default()
    }
    fn pin_decoder(
        &mut self,
        _candidate: Option<&lumina_video_core::decode_attempts::DecodeCandidate>,
    ) -> Result<(), String> {
        Ok(())
    }
    fn set_deinterlace(&mut self, _settings: lumina_video_core::deinterlace::policy::Settings) {}
    fn counters(&self) -> PlayerCounters {
        PlayerCounters::default()
    }
    fn set_video_rect(&mut self, _rect: VideoRect) {}
    fn shows_on_platform_layer(&self) -> bool {
        false
    }
    fn opened_at(&self) -> Option<std::time::Instant> {
        None
    }
    fn stream_marks(&self) -> Option<lumina_video_core::metrics::zap_stages::StreamMarks> {
        None
    }
    fn video_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn embedded_subtitle(&self, _position_secs: f64) -> Option<String> {
        None
    }
    fn bitstream_refusal(&self) -> Option<String> {
        None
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
    pub options: lumina_video_core::decode_attempts::DecodeOptions,
    pub behaviours: Vec<(String, Option<String>, FakeBehaviour)>,
    pub pinned: Option<lumina_video_core::decode_attempts::DecodeCandidate>,
    pub pins: Vec<Option<String>>,
    pub counters: PlayerCounters,
    pub bitstream_refusal: Option<String>,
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
    fn set_audio_output(&mut self, device: Option<&str>) {
        self.0.lock().unwrap().set_audio_output(device)
    }
    fn set_audio_target(&mut self, target: &tv_core::audio::settings::SinkTarget) {
        self.0.lock().unwrap().set_audio_target(target)
    }
    fn set_audio_delay_ms(&mut self, ms: i32) {
        self.0.lock().unwrap().set_audio_delay_ms(ms)
    }
    fn set_audio_preference(
        &mut self,
        preference: lumina_video_core::audio_policy::OutputPreference,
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
        need: &lumina_video_core::decode_attempts::StreamNeed,
    ) -> lumina_video_core::decode_attempts::DecodeOptions {
        self.0.lock().unwrap().decode_options(need)
    }
    fn pin_decoder(
        &mut self,
        candidate: Option<&lumina_video_core::decode_attempts::DecodeCandidate>,
    ) -> Result<(), String> {
        self.0.lock().unwrap().pin_decoder(candidate)
    }
    fn set_deinterlace(&mut self, settings: lumina_video_core::deinterlace::policy::Settings) {
        self.0.lock().unwrap().set_deinterlace(settings)
    }
    fn counters(&self) -> PlayerCounters {
        self.0.lock().unwrap().counters
    }
    fn embedded_subtitle(&self, position_secs: f64) -> Option<String> {
        self.0.lock().unwrap().embedded_subtitle(position_secs)
    }
    fn bitstream_refusal(&self) -> Option<String> {
        self.0.lock().unwrap().bitstream_refusal.clone()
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
    fn set_audio_output(&mut self, device: Option<&str>) {
        self.actions.push(format!("audio_output {device:?}"));
    }
    fn set_audio_delay_ms(&mut self, ms: i32) {
        self.actions.push(format!("audio_delay {ms}"));
    }
    fn set_audio_preference(
        &mut self,
        preference: lumina_video_core::audio_policy::OutputPreference,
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
    fn bitstream_refusal(&self) -> Option<String> {
        self.bitstream_refusal.clone()
    }
    fn decode_options(
        &self,
        _need: &lumina_video_core::decode_attempts::StreamNeed,
    ) -> lumina_video_core::decode_attempts::DecodeOptions {
        self.options.clone()
    }
    fn pin_decoder(
        &mut self,
        candidate: Option<&lumina_video_core::decode_attempts::DecodeCandidate>,
    ) -> Result<(), String> {
        self.pins.push(candidate.map(|c| c.name()));
        self.pinned = candidate.cloned();
        Ok(())
    }
    fn set_deinterlace(&mut self, settings: lumina_video_core::deinterlace::policy::Settings) {
        self.actions.push(format!("deinterlace {settings:?}"));
    }
    fn embedded_subtitle(&self, position_secs: f64) -> Option<String> {
        self.subtitle_cues
            .iter()
            .find(|(s, e, _)| position_secs >= *s && position_secs < *e)
            .map(|(_, _, t)| t.clone())
    }
}
