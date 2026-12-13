use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use hwmedia::{
    Backend, Chunk, ClockOwner, Codec, Event, FlushId, Media, PresentEvent, PresentTarget,
    PresentedVideoDecoder, PresentedVideoDecoderConfig, SubmitError,
};
use lumina_video_core::audio::AudioHandle;
use lumina_video_core::media_backend::{
    AudioDecode, AudioDecoderProvider, AudioOutput, ContainerInfo, Demuxer, DemuxerProvider,
    Packet, StreamInfo, StreamKind,
};
use lumina_video_core::packet_audio::{OUTPUT_CHANNELS, OUTPUT_RATE, PacketAudio};
use lumina_video_core::read_ahead::{READ_AHEAD_BYTES, ReadAhead};

use super::seam::{VideoSeam, hw_codec, packet_pts_us};
use super::{PresentedReading, VideoPlane, VideoRect};
use crate::player::{Aspect, AudioReading, PipelineReading, Player, PlayerEvent, Track};
use crate::video_feed::VideoFeed;

pub const PACKETS_PER_POLL: usize = 64;
const MAX_WAITING_VIDEO: usize = 240;
const DRAINED_US: i64 = i64::MAX / 2;

pub type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;
pub type AudioOutputFactory =
    Box<dyn Fn(Box<dyn AudioDecode>, AudioHandle) -> Result<PacketAudio, String> + Send>;

fn monotonic() -> Clock {
    let start = std::time::Instant::now();
    Arc::new(move || start.elapsed().as_secs_f64())
}

pub fn webos_player(backend: Arc<dyn Backend>, window: Option<String>, screen: (u32, u32)) -> PresentedPlayer {
    PresentedPlayer::new(
        backend,
        Arc::new(lumina_video_core::ffmpeg_media::FfmpegDemuxerProvider),
        Arc::new(lumina_video_core::ffmpeg_media::FfmpegAudioProvider),
        window,
        screen,
    )
    .with_audio_output(Box::new(PacketAudio::open_device))
}

fn layer(window: &Option<String>, r: VideoRect) -> PresentTarget {
    PresentTarget::Layer {
        window: window.clone(),
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
    }
}

fn secs_of(us: i64) -> f64 {
    us as f64 / 1_000_000.0
}

enum Held {
    Packet(Packet),
    Chunk(Chunk),
}

struct Open {
    demux: ReadAhead,
    info: ContainerInfo,
    origin_us: i64,
    seam: Option<VideoSeam>,
    video: Option<Box<PresentedVideoDecoder>>,
    feed: Option<VideoFeed>,
    audio_stream: Option<usize>,
    audio_time_base: (i32, i32),
    audio: Option<PacketAudio>,
    audio_started: bool,
    video_flush: Option<FlushId>,
    video_ended: bool,
    audio_ended: bool,
    held: Option<Held>,
    demux_done: bool,
    first_presented: bool,
    position_us: i64,
    paused: bool,
    meter: crate::play_metrics::FeedMeter,
}

impl Open {
    fn clock_us(&self) -> Option<i64> {
        let audio = self.audio.as_ref()?;
        if audio.is_drained() {
            return Some(DRAINED_US);
        }
        let h = audio.handle();
        h.audio_base_pts()?;
        h.playback_epoch()?;
        Some(h.position().as_micros() as i64 - self.origin_us)
    }

    fn share_clock(&mut self) {
        let clock = self.clock_us();
        if let Some(feed) = self.feed.as_ref() {
            feed.set_clock(clock);
        }
        if let Some(c) = clock.filter(|c| *c < DRAINED_US) {
            self.position_us = c;
        }
    }
}

pub struct PresentedPlayer {
    backend: Arc<dyn Backend>,
    demuxer: Arc<dyn DemuxerProvider>,
    decoders: Arc<dyn AudioDecoderProvider>,
    output: Option<AudioOutputFactory>,
    window: Option<String>,
    rect: VideoRect,
    aspect: Aspect,
    open: Option<Open>,
    events: VecDeque<PlayerEvent>,
    reading: PipelineReading,
    running: bool,
    log: Vec<String>,
    watch: Arc<std::sync::Mutex<VideoRect>>,
    plane: Option<Box<dyn VideoPlane>>,
    clock: Clock,
}

impl PresentedPlayer {
    pub fn new(
        backend: Arc<dyn Backend>,
        demuxer: Arc<dyn DemuxerProvider>,
        decoders: Arc<dyn AudioDecoderProvider>,
        window: Option<String>,
        screen: (u32, u32),
    ) -> PresentedPlayer {
        PresentedPlayer {
            backend,
            demuxer,
            decoders,
            output: None,
            window,
            rect: VideoRect::full(screen),
            aspect: Aspect::Fit,
            open: None,
            events: VecDeque::new(),
            reading: PipelineReading::default(),
            running: false,
            log: Vec::new(),
            watch: Arc::new(std::sync::Mutex::new(VideoRect::full(screen))),
            plane: None,
            clock: monotonic(),
        }
    }

    pub fn with_clock(mut self, clock: Clock) -> PresentedPlayer {
        self.clock = clock;
        self
    }

    pub fn with_plane(mut self, plane: Box<dyn VideoPlane>) -> PresentedPlayer {
        self.plane = Some(plane);
        self
    }

    pub fn with_audio_output(mut self, factory: AudioOutputFactory) -> PresentedPlayer {
        self.output = Some(factory);
        self
    }

    pub fn rect_watch(&self) -> Arc<std::sync::Mutex<VideoRect>> {
        self.watch.clone()
    }

    pub fn video_target(&self) -> Option<PresentTarget> {
        self.open.as_ref().and_then(|o| match (&o.video, &o.feed) {
            (Some(v), _) => Some(v.target().clone()),
            (None, Some(f)) => Some(f.with_decoder(|v| v.target().clone())),
            _ => None,
        })
    }

    pub fn rect(&self) -> VideoRect {
        self.rect
    }

    pub fn log(&self) -> &[String] {
        &self.log
    }

    fn note(&mut self, line: impl Into<String>) {
        let line = line.into();
        log::info!("presented: {line}");
        self.log.push(line);
    }

    fn check_video(&self, video: Option<&StreamInfo>, has_audio: bool) -> Result<Option<Codec>, String> {
        match video {
            Some(v) => {
                let codec = hw_codec(&v.codec);
                if !self.backend.capabilities().can_present(Media::Video, &codec) {
                    return Err(format!(
                        "This TV cannot decode {} video itself, and the app does not decode video on this TV",
                        crate::playback_info::video_codec_name(&v.codec)
                    ));
                }
                Ok(Some(codec))
            }
            None if has_audio => Ok(None),
            None => Err("This file has no video or audio the app can play".into()),
        }
    }

    fn open_audio(&self, stream: &StreamInfo) -> Result<PacketAudio, String> {
        let name = crate::playback_info::audio_codec_name(&stream.codec);
        if self.decoders.supports(stream).is_err() {
            return Err(format!("No decoder for {name} audio on this TV, pick another audio track"));
        }
        let output = self
            .output
            .as_ref()
            .ok_or_else(|| format!("This TV cannot play {name} audio itself and the app has no audio output here"))?;
        let decoder = self
            .decoders
            .open(stream, AudioOutput { sample_rate: OUTPUT_RATE, channels: OUTPUT_CHANNELS })
            .map_err(|e| format!("No decoder for {name} audio on this TV ({e})"))?;
        output(decoder, AudioHandle::new())
    }

    fn tracks(info: &ContainerInfo, selected: Option<usize>) -> Vec<Track> {
        info.streams_of(StreamKind::Audio)
            .map(|a| {
                let mut t = Track::new(a.index as i64, "audio");
                t.lang = a.language.clone();
                t.title = a.title.clone();
                t.codec = Some(a.codec.clone());
                t.channels = Some(a.channels);
                t.sample_rate = Some(a.sample_rate);
                t.selected = selected == Some(a.index);
                t
            })
            .collect()
    }

    fn video_window(&mut self) -> Result<String, String> {
        match self.plane.as_mut() {
            Some(plane) => plane
                .window()
                .map_err(|e| format!("This TV gave the app no video window to show the picture in ({e})")),
            None => self
                .window
                .clone()
                .ok_or_else(|| "This TV gave the app no video window to show the picture in".to_string()),
        }
    }

    fn begin(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        let mut inner = self
            .demuxer
            .open(url)
            .map_err(|e| format!("This file cannot be played, the app cannot open it ({e})"))?;
        let info = inner.info().clone();
        let video_info = info.best(StreamKind::Video).cloned();
        let audio_info = info.best(StreamKind::Audio).cloned();
        let vc = self.check_video(video_info.as_ref(), audio_info.is_some())?;
        let audio = audio_info.as_ref().map(|a| self.open_audio(a)).transpose()?;
        let active: Vec<usize> = video_info.iter().chain(audio_info.iter()).map(|s| s.index).collect();
        let _ = inner.set_active_streams(&active);
        let origin = info.origin();
        if start_secs > 0 {
            let _ = inner.seek(origin + Duration::from_secs(start_secs as u64));
        }
        if video_info.is_some() {
            self.window = Some(self.video_window()?);
        }
        let seam = video_info.as_ref().map(|v| VideoSeam::new(v, origin));
        let video = match (&vc, &seam) {
            (Some(_), Some(seam)) => Some(
                self.backend
                    .open_presented_video_decoder(PresentedVideoDecoderConfig {
                        decoder: seam.config().clone(),
                        target: layer(&self.window, self.rect),
                        clock: ClockOwner::Platform,
                    })
                    .map_err(|e| e.to_string())?,
            ),
            _ => None,
        };
        let size = video_info.as_ref().map(|v| (v.width, v.height));
        if let (Some(plane), Some(size)) = (self.plane.as_mut(), size) {
            plane.place(size, self.rect);
        }
        let audio_note = audio_info.as_ref().map(|a| {
            format!(
                "decoded by the app ({}), output {OUTPUT_RATE} Hz stereo",
                crate::playback_info::audio_codec_name(&a.codec)
            )
        });
        let hardware = vc.as_ref().is_some_and(|c| {
            self.backend
                .capabilities()
                .find(Media::Video, hwmedia::Direction::Decode, c)
                .iter()
                .any(|e| e.implementation == hwmedia::Implementation::Hardware)
        });
        self.reading = PipelineReading {
            decoded_size: size,
            presented: video_info.as_ref().map(|v| PresentedReading {
                audio_codec: audio_info.as_ref().map(|a| a.codec.clone()),
                audio_note: audio_note.clone(),
                ..PresentedReading::describe(
                    self.backend.name(),
                    hardware,
                    &v.codec,
                    (v.width, v.height),
                    v.frame_rate,
                    lumina_video_core::ffmpeg_media::video_format(v).unwrap_or_default(),
                )
            }),
            ..PipelineReading::default()
        };
        self.events.clear();
        self.events
            .push_back(PlayerEvent::Duration(info.duration.map(|d| d.as_secs_f64()).unwrap_or(0.0)));
        self.events
            .push_back(PlayerEvent::Tracks(Self::tracks(&info, audio_info.as_ref().map(|a| a.index))));
        let frame_us = video_info
            .as_ref()
            .and_then(|v| v.frame_rate)
            .filter(|r| *r > 0.0)
            .map(|r| (1_000_000.0 / r as f64) as i64);
        let no_video = video.is_none();
        let (video, feed) = match (video, audio.is_some()) {
            (Some(v), true) => (None, Some(VideoFeed::spawn(v, frame_us, self.clock.clone()))),
            (v, _) => (v, None),
        };
        let mut meter = crate::play_metrics::FeedMeter::default();
        meter.set_frame_interval_us(frame_us);
        self.open = Some(Open {
            demux: ReadAhead::spawn(inner),
            origin_us: origin.as_micros() as i64,
            seam,
            video,
            feed,
            audio_stream: audio_info.as_ref().map(|a| a.index),
            audio_time_base: audio_info.as_ref().map(|a| a.time_base).unwrap_or((1, 1)),
            audio_ended: audio.is_none(),
            audio,
            audio_started: false,
            video_flush: None,
            video_ended: no_video,
            held: None,
            demux_done: false,
            first_presented: no_video,
            position_us: start_secs as i64 * 1_000_000,
            paused: false,
            meter,
            info,
        });
        self.running = true;
        if let Some(n) = &audio_note {
            self.note(format!("audio: {n}"));
        }
        match &video_info {
            Some(v) => self.note(format!("opened {} {}x{} on layer {:?}", v.codec, v.width, v.height, self.rect)),
            None => self.note("opened audio only"),
        }
        Ok(())
    }

    fn close(&mut self) {
        if let Some(mut o) = self.open.take() {
            if let Some(v) = o.video.as_mut() {
                v.close();
            }
            if let Some(f) = o.feed.as_mut() {
                f.close();
            }
            if let Some(a) = o.audio.as_ref() {
                let m = a.metrics();
                log::info!(
                    "audio closed: read {} samples, underruns {}, dropped video {}",
                    m.total_read,
                    m.stall_count,
                    o.feed.as_ref().map(|f| f.dropped()).unwrap_or(0)
                );
            }
        }
        self.running = false;
    }

    fn fail(&mut self, message: String) {
        self.note(format!("failed: {message}"));
        self.events.push_back(PlayerEvent::Failed(message));
        self.close();
    }

    fn submit_video(o: &mut Open, chunk: Chunk, now: f64) -> Result<Option<Held>, String> {
        if let Some(feed) = o.feed.as_ref() {
            feed.push(chunk);
            return Ok(None);
        }
        let Some(video) = o.video.as_mut() else {
            return Ok(None);
        };
        let pts = chunk.pts_us;
        match video.submit(chunk) {
            Ok(()) => {
                o.meter.sent(now, pts, None);
                o.position_us = pts;
                Ok(None)
            }
            Err(SubmitError::Full(c)) => Ok(Some(Held::Chunk(c))),
            Err(SubmitError::Failed(e, _)) => Err(e.to_string()),
        }
    }

    fn submit(o: &mut Open, held: Held, now: f64) -> Result<Option<Held>, String> {
        let packet = match held {
            Held::Chunk(c) => return Self::submit_video(o, c, now),
            Held::Packet(p) => p,
        };
        if Some(packet.stream) == o.audio_stream {
            let Some(audio) = o.audio.as_mut() else {
                return Ok(None);
            };
            if !audio.has_room() {
                return Ok(Some(Held::Packet(packet)));
            }
            audio.push(&packet).map_err(|e| e.to_string())?;
            if !o.audio_started {
                o.audio_started = true;
                audio.start();
            }
            if o.seam.is_none()
                && let Some(p) = packet_pts_us(&packet, o.audio_time_base, o.origin_us)
                && o.clock_us().is_none()
            {
                o.position_us = p;
            }
            return Ok(None);
        }
        let chunk = match o.seam.as_ref() {
            Some(seam) => seam.chunk(&packet)?,
            None => None,
        };
        match chunk {
            Some(c) => Self::submit_video(o, c, now),
            None => Ok(None),
        }
    }

    fn end_of_stream(o: &mut Open) -> Result<(), String> {
        o.demux_done = true;
        if let Some(v) = o.video.as_mut() {
            o.video_flush = Some(v.flush().map_err(|e| e.to_string())?);
        }
        if let Some(a) = o.audio.as_mut() {
            a.finish().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn pump(&mut self) -> Result<(), String> {
        let now = (self.clock)();
        let queue = self.plane.as_mut().and_then(|p| p.render_queue());
        let Some(o) = self.open.as_mut() else {
            return Ok(());
        };
        if o.paused {
            return Ok(());
        }
        o.meter.feed(now);
        if o.seam.is_some() {
            o.meter.queue(queue);
        }
        o.meter.read_total(now, o.demux.fill().read_bytes);
        o.share_clock();
        for _ in 0..PACKETS_PER_POLL {
            let waiting = o.feed.as_ref().map(|f| f.waiting()).unwrap_or(0);
            if o.demux_done || waiting > MAX_WAITING_VIDEO {
                break;
            }
            let next = match o.held.take() {
                Some(h) => h,
                None => match o.demux.try_read() {
                    None => break,
                    Some(Err(e)) => return Err(e.to_string()),
                    Some(Ok(None)) => {
                        Self::end_of_stream(o)?;
                        break;
                    }
                    Some(Ok(Some(p))) => Held::Packet(p),
                },
            };
            if let Some(back) = Self::submit(o, next, now)? {
                o.held = Some(back);
                break;
            }
        }
        o.share_clock();
        Ok(())
    }

    fn drain(&mut self) -> Result<(), String> {
        let Some(o) = self.open.as_mut() else {
            return Ok(());
        };
        let mut out = Vec::new();
        if let Some(v) = o.video.as_mut() {
            while let Some(e) = v.poll() {
                out.push(e);
            }
        }
        if let Some(f) = o.feed.as_ref() {
            out.extend(f.take_events());
        }
        let mut notes = Vec::new();
        for e in out {
            match e {
                Event::Output(PresentEvent::Started) => notes.push("video started".to_string()),
                Event::Output(PresentEvent::FirstFramePresented { pts_us }) => {
                    notes.push(format!("video first presented at {pts_us} us"));
                    if !o.first_presented {
                        o.first_presented = true;
                        self.events.push_back(PlayerEvent::Position(secs_of(pts_us)));
                    }
                }
                Event::Output(PresentEvent::Ended) => {
                    o.video_ended = true;
                    notes.push("video ended".to_string());
                }
                Event::Error(e) => return Err(e.to_string()),
                Event::Flushed(_) | Event::FormatChanged(_) | Event::NeedMoreInput => {}
            }
        }
        for n in notes {
            self.note(n);
        }
        Ok(())
    }

    fn step(&mut self) -> Result<(), String> {
        self.pump()?;
        self.drain()?;
        let Some(o) = self.open.as_mut() else {
            return Ok(());
        };
        if o.first_presented && !o.paused {
            self.events.push_back(PlayerEvent::Position(secs_of(o.position_us)));
        }
        if o.demux_done
            && o.video_flush.is_none()
            && let Some(f) = o.feed.as_ref()
            && f.waiting() == 0
        {
            o.video_flush = Some(f.flush()?);
        }
        if o.demux_done && !o.audio_ended && o.audio.as_ref().is_some_and(|a| a.is_drained()) {
            o.audio_ended = true;
            log::info!("presented: audio ended");
        }
        if o.demux_done && o.video_ended && o.audio_ended {
            self.events.push_back(PlayerEvent::Ended { finished: true });
            self.close();
        }
        Ok(())
    }

    fn restart_streams(&mut self, secs: f64) {
        let Some(o) = self.open.as_mut() else {
            return;
        };
        let secs = secs.max(0.0);
        let _ = o.demux.seek(Duration::from_secs_f64(secs) + Duration::from_micros(o.origin_us as u64));
        let reset = match o.video.as_mut() {
            Some(v) => v.reset().map_err(|e| e.to_string()),
            None => Ok(()),
        }
        .and_then(|()| match o.feed.as_ref() {
            Some(f) => f.reset(),
            None => Ok(()),
        });
        if let Some(a) = o.audio.as_mut() {
            a.flush();
        }
        o.meter.restart();
        if let Err(e) = reset {
            self.fail(e);
            return;
        }
        let has_video = o.seam.is_some();
        o.held = None;
        o.demux_done = false;
        o.video_flush = None;
        o.video_ended = !has_video;
        o.audio_ended = o.audio.is_none();
        o.first_presented = !has_video;
        o.position_us = (secs * 1_000_000.0) as i64;
        self.events.push_back(PlayerEvent::Position(secs));
        self.note(format!("seek to {secs:.1} s, decoders reset"));
    }

    fn position_secs(&self) -> f64 {
        self.open.as_ref().map(|o| secs_of(o.position_us)).unwrap_or(0.0)
    }

    fn duration_secs(&self) -> f64 {
        self.open
            .as_ref()
            .and_then(|o| o.info.duration)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    }

    fn audio_reading_of(o: &Open, r: &mut PipelineReading) {
        let Some(a) = o.audio.as_ref() else {
            return;
        };
        let m = a.metrics();
        let per_ms = (OUTPUT_RATE as usize * OUTPUT_CHANNELS as usize) / 1000;
        let h = r.audio_health.get_or_insert_with(Default::default);
        h.underruns = Some(m.stall_count);
        h.buffer_ms = Some((m.fill_samples / per_ms.max(1)) as u32);
        let f = r.feed.get_or_insert_with(Default::default);
        f.sink_delay_ms = Some(a.handle().output_delay().as_secs_f32() * 1000.0);
    }
}

impl Player for PresentedPlayer {
    fn start(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        self.close();
        self.begin(url, start_secs).inspect_err(|e| {
            self.log.push(format!("refused: {e}"));
        })
    }

    fn toggle_pause(&mut self) {
        let Some(o) = self.open.as_mut() else {
            return;
        };
        o.paused = !o.paused;
        let paused = o.paused;
        if let Some(a) = o.audio.as_mut().filter(|_| o.audio_started) {
            if paused {
                a.pause();
            } else {
                a.play();
            }
        }
        if let Some(f) = o.feed.as_ref() {
            f.set_paused(paused);
        }
        self.events.push_back(PlayerEvent::Paused(paused));
    }

    fn seek(&mut self, delta_secs: f64) {
        let to = (self.position_secs() + delta_secs).clamp(0.0, self.duration_secs().max(0.0));
        self.restart_streams(to);
    }

    fn seek_to(&mut self, secs: f64) {
        self.restart_streams(secs.clamp(0.0, self.duration_secs().max(0.0)));
    }

    fn set_audio(&mut self, id: i64) {
        let Some(o) = self.open.as_ref() else {
            return;
        };
        let Some(stream) = o.info.streams_of(StreamKind::Audio).find(|s| s.index as i64 == id).cloned() else {
            return;
        };
        let audio = match self.open_audio(&stream) {
            Ok(a) => a,
            Err(e) => {
                self.events.push_back(PlayerEvent::Failed(e));
                return;
            }
        };
        let at = self.position_secs();
        let Some(o) = self.open.as_mut() else {
            return;
        };
        let active: Vec<usize> = o.seam.iter().map(|s| s.stream()).chain([stream.index]).collect();
        let _ = o.demux.set_active_streams(&active);
        o.audio = Some(audio);
        o.audio_started = false;
        o.audio_stream = Some(stream.index);
        o.audio_time_base = stream.time_base;
        let tracks = Self::tracks(&o.info, Some(stream.index));
        self.restart_streams(at);
        self.events.push_back(PlayerEvent::Tracks(tracks));
    }

    fn set_subtitle(&mut self, _id: Option<i64>) {}

    fn stop(&mut self) {
        self.close();
    }

    fn poll(&mut self) -> Vec<PlayerEvent> {
        if self.open.is_some()
            && let Err(e) = self.step()
        {
            self.fail(e);
        }
        self.events.drain(..).collect()
    }

    fn is_running(&self) -> bool {
        self.running
    }

    fn set_aspect(&mut self, aspect: Aspect) {
        self.aspect = aspect;
    }

    fn set_video_rect(&mut self, rect: VideoRect) {
        if rect == self.rect {
            return;
        }
        self.rect = rect;
        *self.watch.lock().unwrap_or_else(|e| e.into_inner()) = rect;
        let target = layer(&self.window, rect);
        if let (Some(plane), Some(size)) = (self.plane.as_mut(), self.reading.decoded_size)
            && self.open.is_some()
        {
            plane.place(size, rect);
        }
        if let Some(o) = self.open.as_mut() {
            let result = match (o.video.as_mut(), o.feed.as_ref()) {
                (Some(v), _) => v.set_target(target),
                (None, Some(f)) => f.with_decoder(|v| v.set_target(target)),
                _ => Ok(()),
            };
            if let Err(e) = result {
                self.note(format!("set_target refused: {e}"));
            }
        }
    }

    fn video_size(&self) -> Option<(u32, u32)> {
        self.reading.decoded_size
    }

    fn reading(&self) -> PipelineReading {
        let mut r = self.reading.clone();
        let Some(o) = self.open.as_ref() else {
            return r;
        };
        let now = (self.clock)();
        o.meter.fill_sends(&mut r);
        o.meter.fill_pump(&mut r, now);
        if let Some(f) = o.feed.as_ref() {
            f.fill(&mut r);
        }
        Self::audio_reading_of(o, &mut r);
        let d = o.demux.fill();
        r.buffer_percent = Some((d.buffered_bytes * 100 / READ_AHEAD_BYTES as u64).min(100) as i32);
        let f = r.feed.get_or_insert_with(Default::default);
        f.read_ahead_kb = Some(d.buffered_bytes / 1024);
        f.read_ahead_dry = d.dry;
        f.position_secs = secs_of(o.position_us);
        r
    }

    fn audio_reading(&self) -> Option<AudioReading> {
        let m = self.open.as_ref()?.audio.as_ref()?.metrics();
        Some(AudioReading { frames: m.total_read / OUTPUT_CHANNELS as u64, rms: 0.0, peak: 0.0 })
    }
}
