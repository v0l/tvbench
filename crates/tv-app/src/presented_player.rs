use std::collections::VecDeque;
use std::sync::Arc;

use hwmedia::{
    AudioDecoderConfig, Backend, ClockOwner, Codec, Event, FlushId, Media, PresentEvent,
    PresentTarget, PresentedAudioDecoder, PresentedAudioDecoderConfig, PresentedVideoDecoder,
    PresentedVideoDecoderConfig, SubmitError, VideoDecoderConfig,
};

use crate::app_audio::{AudioOut, SinkFactory};
use crate::audio_route::{AudioRoute, audio_route};
use crate::demux::{DemuxOpener, Demuxer, MediaInfo, Packet, PacketKind, hw_codec};
use crate::soft_audio::SoftDecoder;
use crate::player::{Aspect, AudioReading, Player, PlayerEvent, PipelineReading, Track};

pub const PACKETS_PER_POLL: usize = 64;
const MAX_WAITING_VIDEO: usize = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl VideoRect {
    pub fn full(screen: (u32, u32)) -> VideoRect {
        VideoRect {
            x: 0,
            y: 0,
            width: screen.0.max(1),
            height: screen.1.max(1),
        }
    }
}

pub fn video_rect(video: Option<(u32, u32)>, screen: (u32, u32), aspect: Aspect) -> VideoRect {
    let full = VideoRect::full(screen);
    let Some((vw, vh)) = video.filter(|v| v.0 > 0 && v.1 > 0) else {
        return full;
    };
    if aspect != Aspect::Fit {
        return full;
    }
    let (sw, sh) = (full.width as f64, full.height as f64);
    let scale = (sw / vw as f64).min(sh / vh as f64);
    let w = ((vw as f64 * scale).round() as u32).clamp(1, full.width);
    let h = ((vh as f64 * scale).round() as u32).clamp(1, full.height);
    VideoRect {
        x: ((full.width - w) / 2) as i32,
        y: ((full.height - h) / 2) as i32,
        width: w,
        height: h,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresentedReading {
    pub backend: String,
    pub hardware: bool,
    pub video_codec: String,
    pub profile: Option<String>,
    pub level: Option<String>,
    pub bit_depth: u8,
    pub chroma: Option<&'static str>,
    pub size: (u32, u32),
    pub frame_rate: Option<f32>,
    pub audio_codec: Option<String>,
    pub audio_note: Option<String>,
}

fn h264_profile(idc: u8) -> Option<&'static str> {
    Some(match idc {
        66 => "Baseline",
        77 => "Main",
        88 => "Extended",
        100 => "High",
        110 => "High 10",
        122 => "High 4:2:2",
        244 => "High 4:4:4 Predictive",
        _ => return None,
    })
}

fn hevc_profile(idc: u8) -> Option<&'static str> {
    Some(match idc {
        1 => "Main",
        2 => "Main 10",
        3 => "Main Still Picture",
        4 => "Range Extensions",
        _ => return None,
    })
}

fn chroma_name(format: u8) -> Option<&'static str> {
    Some(match format {
        0 => "4:0:0",
        1 => "4:2:0",
        2 => "4:2:2",
        3 => "4:4:4",
        _ => return None,
    })
}

fn level_text(level: u32, per_unit: u32) -> String {
    let (major, minor) = (level / per_unit, (level % per_unit) * 10 / per_unit);
    format!("{major}.{minor}")
}

impl PresentedReading {
    pub fn describe(backend: &str, hardware: bool, v: &crate::demux::VideoInfo) -> PresentedReading {
        let hevc = matches!(v.codec.as_str(), "hevc" | "h265");
        let sps = v.sps.filter(|s| s.profile_idc != 0);
        PresentedReading {
            backend: backend.to_string(),
            hardware,
            video_codec: crate::playback_info::video_codec_name(&v.codec),
            profile: sps
                .and_then(|s| if hevc { hevc_profile(s.profile_idc) } else { h264_profile(s.profile_idc) })
                .map(str::to_string),
            level: sps
                .filter(|s| s.level_idc != 0)
                .map(|s| level_text(s.level_idc as u32, if hevc { 30 } else { 10 })),
            bit_depth: v.bit_depth,
            chroma: sps.and_then(|s| chroma_name(s.chroma_format)),
            size: (v.width, v.height),
            frame_rate: v.frame_rate.filter(|f| *f > 0.0),
            audio_codec: None,
            audio_note: None,
        }
    }

    pub fn decoder_text(&self) -> String {
        let kind = if self.hardware { "hardware decoder" } else { "decoder" };
        let mut codec = self.video_codec.clone();
        if let Some(p) = &self.profile {
            codec.push(' ');
            codec.push_str(p);
        }
        if let Some(l) = &self.level {
            codec.push_str(&format!(" level {l}"));
        }
        let mut parts = vec![format!("hwmedia {} {kind}", self.backend), codec];
        let mut depth = format!("{} bit", self.bit_depth);
        if let Some(c) = self.chroma {
            depth.push(' ');
            depth.push_str(c);
        }
        parts.push(depth);
        parts.push(format!("{}x{}", self.size.0, self.size.1));
        if let Some(f) = self.frame_rate {
            let fps = format!("{f:.3}");
            parts.push(format!("{} fps", fps.trim_end_matches('0').trim_end_matches('.')));
        }
        parts.join(", ")
    }
}

pub trait VideoPlane: Send {
    fn window(&mut self) -> Result<String, String>;
    fn place(&mut self, video: (u32, u32), rect: VideoRect);
    fn render_queue(&mut self) -> Option<u32> {
        None
    }
}

pub type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;

fn monotonic() -> Clock {
    let start = std::time::Instant::now();
    Arc::new(move || start.elapsed().as_secs_f64())
}

pub fn webos_player(
    backend: Arc<dyn Backend>,
    window: Option<String>,
    screen: (u32, u32),
) -> PresentedPlayer {
    PresentedPlayer::new(
        backend,
        Box::new(crate::demux::ContainerOpener),
        window,
        screen,
    )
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

fn pts_secs(pts_us: i64) -> f64 {
    pts_us as f64 / 1_000_000.0
}

struct Open {
    demux: Box<dyn Demuxer>,
    video: Option<Box<PresentedVideoDecoder>>,
    audio: Option<Box<PresentedAudioDecoder>>,
    soft: Option<AudioOut>,
    video_flush: Option<FlushId>,
    audio_flush: Option<FlushId>,
    video_ended: bool,
    audio_ended: bool,
    held: Option<Packet>,
    demux_done: bool,
    first_presented: bool,
    position_us: i64,
    paused: bool,
    announced: bool,
    feed: Option<crate::video_feed::VideoFeed>,
    meter: crate::play_metrics::FeedMeter,
    now: f64,
}

pub struct PresentedPlayer {
    backend: Arc<dyn Backend>,
    opener: Box<dyn DemuxOpener>,
    window: Option<String>,
    rect: VideoRect,
    aspect: Aspect,
    open: Option<Open>,
    events: VecDeque<PlayerEvent>,
    reading: PipelineReading,
    running: bool,
    log: Vec<String>,
    watch: Arc<std::sync::Mutex<VideoRect>>,
    sink_factory: Option<SinkFactory>,
    plane: Option<Box<dyn VideoPlane>>,
    clock: Clock,
}

impl PresentedPlayer {
    pub fn new(
        backend: Arc<dyn Backend>,
        opener: Box<dyn DemuxOpener>,
        window: Option<String>,
        screen: (u32, u32),
    ) -> PresentedPlayer {
        PresentedPlayer {
            backend,
            opener,
            window,
            rect: VideoRect::full(screen),
            aspect: Aspect::Fit,
            open: None,
            events: VecDeque::new(),
            reading: PipelineReading::default(),
            running: false,
            log: Vec::new(),
            watch: Arc::new(std::sync::Mutex::new(VideoRect::full(screen))),
            sink_factory: None,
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

    pub fn with_audio_sink(mut self, factory: SinkFactory) -> PresentedPlayer {
        self.sink_factory = Some(factory);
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

    fn check_codecs(&self, info: &MediaInfo) -> Result<(Option<Codec>, Option<AudioRoute>), String> {
        let caps = self.backend.capabilities();
        let vc = match &info.video {
            Some(video) => {
                let vc = hw_codec(&video.codec);
                if !caps.can_present(Media::Video, &vc) {
                    return Err(format!(
                        "This TV cannot decode {} video itself, and the app does not decode video on this TV",
                        crate::playback_info::video_codec_name(&video.codec)
                    ));
                }
                Some(vc)
            }
            None if info.selected().is_some() => None,
            None => return Err("This file has no video or audio the app can play".into()),
        };
        let route = match info.selected() {
            Some(a) => Some(audio_route(&caps, &a.codec, self.sink_factory.is_some())?),
            None => None,
        };
        Ok((vc, route))
    }

    fn open_soft(&self, info: &MediaInfo, codec: crate::soft_audio::SoftCodec) -> Result<AudioOut, String> {
        let a = info.selected().ok_or("no audio track")?;
        let factory = self.sink_factory.as_ref().ok_or("no audio output on this build")?;
        let decoder = SoftDecoder::new(codec, a)?;
        let sink = factory()?;
        Ok(AudioOut::new(decoder, sink))
    }

    fn open_route(&self, info: &MediaInfo, route: AudioRoute) -> Result<(Option<Box<PresentedAudioDecoder>>, Option<AudioOut>), String> {
        match route {
            AudioRoute::Presented(c) => Ok((Some(self.open_audio(info, c)?), None)),
            AudioRoute::Soft(c) => Ok((None, Some(self.open_soft(info, c)?))),
        }
    }

    fn open_audio(
        &self,
        info: &MediaInfo,
        codec: Codec,
    ) -> Result<Box<PresentedAudioDecoder>, String> {
        let a = info.selected().ok_or("no audio track")?;
        self.backend
            .open_presented_audio_decoder(PresentedAudioDecoderConfig {
                decoder: AudioDecoderConfig {
                    codec,
                    sample_rate: a.sample_rate,
                    channels: a.channels,
                    side_data: a.side_data.clone(),
                    ..Default::default()
                },
                target: PresentTarget::Default,
                clock: ClockOwner::Platform,
            })
            .map_err(|e| e.to_string())
    }

    fn tracks(info: &MediaInfo) -> Vec<Track> {
        info.audio
            .iter()
            .map(|a| {
                let mut t = Track::new(a.id, "audio");
                t.lang = a.lang.clone();
                t.title = a.title.clone();
                t.codec = Some(a.codec.clone());
                t.channels = Some(a.channels as u32);
                t.sample_rate = Some(a.sample_rate);
                t.selected = info.selected_audio == Some(a.id);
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
        let demux: Box<dyn Demuxer> =
            Box::new(crate::demux::threaded::ThreadedDemuxer::spawn(self.opener.open(url, start_secs as f64)?));
        let info = demux.info().clone();
        let (vc, route) = self.check_codecs(&info)?;
        if info.video.is_some() {
            self.window = Some(self.video_window()?);
        }
        if let Some(v) = &info.video {
            log::info!(
                "presented: opening {} {}x{} depth {} audio {:?} window {:?}",
                v.codec,
                v.width,
                v.height,
                v.bit_depth,
                info.selected().map(|a| (&a.codec, a.channels, a.sample_rate)),
                self.window
            );
        }
        let video = match (&vc, &info.video) {
            (Some(vc), Some(v)) => Some(
                self.backend
                    .open_presented_video_decoder(PresentedVideoDecoderConfig {
                        decoder: VideoDecoderConfig {
                            codec: vc.clone(),
                            width: v.width,
                            height: v.height,
                            bit_depth: v.bit_depth,
                            side_data: v.side_data.clone(),
                            ..Default::default()
                        },
                        target: layer(&self.window, self.rect),
                        clock: ClockOwner::Platform,
                    })
                    .map_err(|e| e.to_string())?,
            ),
            _ => None,
        };
        let (audio, soft) = match route {
            Some(r) => self.open_route(&info, r)?,
            None => (None, None),
        };
        let size = info.video.as_ref().map(|v| (v.width, v.height));
        if let (Some(plane), Some(size)) = (self.plane.as_mut(), size) {
            plane.place(size, self.rect);
        }
        let audio_note = soft.as_ref().map(|s| s.description());
        self.reading = PipelineReading {
            decoded_size: size,
            fps: None,
            presented: info.video.as_ref().map(|v| {
                let hardware = vc.as_ref().is_some_and(|c| {
                    self.backend
                        .capabilities()
                        .find(Media::Video, hwmedia::Direction::Decode, c)
                        .iter()
                        .any(|e| e.implementation == hwmedia::Implementation::Hardware)
                });
                PresentedReading {
                    audio_codec: info.selected().map(|a| a.codec.clone()),
                    audio_note: audio_note.clone(),
                    ..PresentedReading::describe(self.backend.name(), hardware, v)
                }
            }),
            ..PipelineReading::default()
        };
        self.events.clear();
        self.events.push_back(PlayerEvent::Duration(info.duration_secs));
        self.events.push_back(PlayerEvent::Tracks(Self::tracks(&info)));
        let no_video = video.is_none();
        let frame_us = info
            .video
            .as_ref()
            .and_then(|v| v.frame_rate)
            .filter(|r| *r > 0.0)
            .map(|r| (1_000_000.0 / r as f64) as i64);
        let (video, feed) = match (video, soft.is_some()) {
            (Some(v), true) => (None, Some(crate::video_feed::VideoFeed::spawn(v, frame_us, self.clock.clone()))),
            (v, _) => (v, None),
        };
        self.open = Some(Open {
            demux,
            video,
            feed,
            audio,
            soft,
            video_flush: None,
            audio_flush: None,
            video_ended: no_video,
            audio_ended: false,
            held: None,
            demux_done: false,
            first_presented: no_video,
            position_us: start_secs as i64 * 1_000_000,
            paused: false,
            announced: false,
            meter: {
                let mut m = crate::play_metrics::FeedMeter::default();
                m.set_frame_interval_us(frame_us);
                m
            },
            now: (self.clock)(),
        });
        self.running = true;
        if let Some(n) = &audio_note {
            self.note(format!("audio: {n}"));
        }
        match &info.video {
            Some(v) => self.note(format!(
                "opened {} {}x{} on layer {:?}",
                v.codec, v.width, v.height, self.rect
            )),
            None => self.note("opened audio only"),
        }
        Ok(())
    }

    fn close(&mut self) {
        if let Some(mut o) = self.open.take() {
            if let Some(v) = o.video.as_mut() {
                v.close();
            }
            let fed_dropped = o.feed.as_ref().map(|f| f.dropped()).unwrap_or(0);
            if let Some(f) = o.feed.as_mut() {
                f.close();
            }
            if let Some(a) = o.audio.as_mut() {
                a.close();
            }
            if let Some(s) = o.soft.as_ref() {
                let st = s.stats();
                log::info!(
                    "soft audio closed: decoded {} frames, written {}, underruns {}, decode errors {}, dropped video {}, adjust {:.5}",
                    st.decoded_frames, st.written_frames, st.underruns, st.decode_errors, fed_dropped, st.adjust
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

    fn submit(o: &mut Open, packet: Packet) -> Result<Option<Packet>, String> {
        if packet.kind == PacketKind::Audio
            && let Some(soft) = o.soft.as_mut()
        {
            if !soft.has_room() {
                return Ok(Some(packet));
            }
            soft.push_packet(&packet.chunk.data, packet.chunk.pts_us);
            return Ok(None);
        }
        if packet.kind == PacketKind::Video {
            if let Some(feed) = o.feed.as_ref() {
                feed.push(packet);
                return Ok(None);
            }
            let Some(video) = o.video.as_mut() else {
                return Ok(None);
            };
            return match video.submit(packet.chunk.clone()) {
                Ok(()) => {
                    o.meter.sent(o.now, packet.chunk.pts_us, None);
                    Ok(None)
                }
                Err(SubmitError::Full(_)) => Ok(Some(packet)),
                Err(SubmitError::Failed(e, _)) => Err(e.to_string()),
            };
        }
        let Some(audio) = o.audio.as_mut() else {
            return Ok(None);
        };
        match audio.submit(packet.chunk.clone()) {
            Ok(()) => Ok(None),
            Err(SubmitError::Full(_)) => Ok(Some(packet)),
            Err(SubmitError::Failed(e, _)) => Err(e.to_string()),
        }
    }

    fn waiting_video(o: &Open) -> usize {
        o.feed.as_ref().map(|f| f.waiting()).unwrap_or(0)
    }

    fn has_video(o: &Open) -> bool {
        o.video.is_some() || o.feed.is_some()
    }

    fn share_clock(o: &mut Open) {
        if let (Some(soft), Some(feed)) = (o.soft.as_mut(), o.feed.as_ref()) {
            feed.set_clock(soft.clock_us());
        }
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
        o.now = now;
        o.meter.feed(now);
        if Self::has_video(o) {
            o.meter.queue(queue);
        }
        if let Some(f) = o.demux.fill() {
            o.meter.net.set_total(now, f.read_bytes);
        }
        if let Some(soft) = o.soft.as_mut() {
            soft.pump();
        }
        Self::share_clock(o);
        for _ in 0..PACKETS_PER_POLL {
            if o.demux_done || Self::waiting_video(o) > MAX_WAITING_VIDEO {
                break;
            }
            if o.held.is_none() && !o.demux.ready() {
                break;
            }
            let packet = match o.held.take() {
                Some(p) => p,
                None => match o.demux.next()? {
                    Some(p) => p,
                    None => {
                        o.demux_done = true;
                        if let Some(v) = o.video.as_mut() {
                            o.video_flush = Some(v.flush().map_err(|e| e.to_string())?);
                        }
                        if let Some(a) = o.audio.as_mut() {
                            o.audio_flush = Some(a.flush().map_err(|e| e.to_string())?);
                        } else if let Some(s) = o.soft.as_mut() {
                            s.finish();
                        } else {
                            o.audio_ended = true;
                        }
                        break;
                    }
                },
            };
            let video_pts = (packet.kind == PacketKind::Video).then_some(packet.chunk.pts_us);
            let audio_pts = (packet.kind == PacketKind::Audio && !Self::has_video(o))
                .then_some(packet.chunk.pts_us);
            match Self::submit(o, packet)? {
                Some(back) => {
                    o.held = Some(back);
                    break;
                }
                None => {
                    if let Some(p) = video_pts.or(audio_pts) {
                        o.position_us = p;
                    }
                }
            }
        }
        if let Some(soft) = o.soft.as_mut() {
            soft.pump();
            if let Some(c) = soft.clock_us() {
                o.position_us = c;
            }
            Self::share_clock(o);
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<(), String> {
        let Some(o) = self.open.as_mut() else {
            return Ok(());
        };
        let mut out = Vec::new();
        if let Some(v) = o.video.as_mut() {
            while let Some(e) = v.poll() {
                out.push((true, e));
            }
        }
        if let Some(f) = o.feed.as_ref() {
            out.extend(f.take_events().into_iter().map(|e| (true, e)));
        }
        if let Some(a) = o.audio.as_mut() {
            while let Some(e) = a.poll() {
                out.push((false, e));
            }
        }
        let mut notes = Vec::new();
        for (is_video, e) in out {
            match e {
                Event::Output(PresentEvent::Started) => {
                    notes.push(format!("{} started", if is_video { "video" } else { "audio" }));
                }
                Event::Output(PresentEvent::FirstFramePresented { pts_us }) => {
                    notes.push(format!(
                        "{} first presented at {pts_us} us",
                        if is_video { "video" } else { "audio" }
                    ));
                    if is_video && !o.first_presented {
                        o.first_presented = true;
                        self.events.push_back(PlayerEvent::Position(pts_secs(pts_us)));
                    }
                }
                Event::Output(PresentEvent::Ended) => {
                    if is_video {
                        o.video_ended = true;
                    } else {
                        o.audio_ended = true;
                    }
                    notes.push(format!("{} ended", if is_video { "video" } else { "audio" }));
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
        if o.first_presented {
            if !o.announced {
                o.announced = true;
            }
            if !o.paused {
                self.events
                    .push_back(PlayerEvent::Position(pts_secs(o.position_us)));
            }
        }
        if o.demux_done
            && o.video_flush.is_none()
            && let Some(f) = o.feed.as_ref()
            && f.waiting() == 0
        {
            o.video_flush = Some(f.flush()?);
        }
        if o.demux_done && !o.audio_ended && o.soft.as_ref().is_some_and(|s| s.is_drained()) {
            o.audio_ended = true;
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
        if let Err(e) = o.demux.seek(secs.max(0.0)) {
            self.fail(e);
            return;
        }
        let reset = match o.video.as_mut() {
            Some(v) => v.reset().map_err(|e| e.to_string()),
            None => Ok(()),
        }
        .and_then(|()| match o.feed.as_ref() {
            Some(f) => f.reset(),
            None => Ok(()),
        })
        .and_then(|()| match o.audio.as_mut() {
            Some(a) => a.reset().map_err(|e| e.to_string()),
            None => Ok(()),
        });
        if let Some(s) = o.soft.as_mut() {
            s.reset();
        }
        o.meter.restart();
        if let Err(e) = reset {
            self.fail(e);
            return;
        }
        o.held = None;
        o.demux_done = false;
        o.video_flush = None;
        o.audio_flush = None;
        o.video_ended = !Self::has_video(o);
        o.audio_ended = o.audio.is_none() && o.soft.is_none();
        o.first_presented = !Self::has_video(o);
        o.position_us = (secs.max(0.0) * 1_000_000.0) as i64;
        self.events.push_back(PlayerEvent::Position(secs.max(0.0)));
        self.note(format!("seek to {secs:.1} s, decoders reset"));
    }

    fn position_secs(&self) -> f64 {
        self.open
            .as_ref()
            .map(|o| pts_secs(o.position_us))
            .unwrap_or(0.0)
    }

    fn duration_secs(&self) -> f64 {
        self.open
            .as_ref()
            .map(|o| o.demux.info().duration_secs)
            .unwrap_or(0.0)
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
        if let Some(s) = o.soft.as_mut() {
            s.set_paused(paused);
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
        let Some(o) = self.open.as_mut() else {
            return;
        };
        let Some(info) = o.demux.info().audio.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        let caps = self.backend.capabilities();
        let route = match audio_route(&caps, &info.codec, self.sink_factory.is_some()) {
            Ok(r) => r,
            Err(e) => {
                self.events.push_back(PlayerEvent::Failed(e));
                return;
            }
        };
        if let Err(e) = o.demux.select_audio(id) {
            self.fail(e);
            return;
        }
        let mut media = o.demux.info().clone();
        media.selected_audio = Some(id);
        let at = self.position_secs();
        match self.open_route(&media, route) {
            Ok((a, soft)) => {
                if let Some(o) = self.open.as_mut() {
                    if let Some(old) = o.audio.as_mut() {
                        old.close();
                    }
                    o.audio = a;
                    o.soft = soft;
                }
                self.restart_streams(at);
                self.events.push_back(PlayerEvent::Tracks(Self::tracks(&media)));
            }
            Err(e) => self.fail(e),
        }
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
        *self.watch.lock().unwrap() = rect;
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
        self.reading.clone()
    }

    fn audio_reading(&self) -> Option<AudioReading> {
        let st = self.open.as_ref()?.soft.as_ref()?.stats();
        Some(AudioReading { frames: st.written_frames, rms: 0.0, peak: st.peak })
    }

    fn play_stats(&self) -> Option<crate::play_metrics::PlayStats> {
        let o = self.open.as_ref()?;
        let now = (self.clock)();
        let mut s = crate::play_metrics::PlayStats {
            decode_path: self
                .reading
                .presented
                .as_ref()
                .map(|r| format!("presented {} {}x{}", r.video_codec, r.size.0, r.size.1))
                .unwrap_or_else(|| "audio only".into()),
            position_secs: pts_secs(o.position_us),
            held_video: 0,
            ..Default::default()
        };
        o.meter.fill(&mut s);
        if let Some(f) = o.feed.as_ref() {
            f.fill(&mut s);
        }
        if let Some(soft) = o.soft.as_ref() {
            let st = soft.stats();
            s.audio_queue_ms = Some(soft.queue_ms());
            s.sink_delay_ms = Some(soft.sink_ms());
            s.underruns = st.underruns;
            s.resample_adjust = Some(st.adjust);
        }
        if let Some(f) = o.demux.fill() {
            s.read_ahead_bytes = Some(f.buffered_bytes);
            s.read_ahead_dry = f.dry;
            s.net_total_bytes = Some(f.read_bytes);
            s.net_rate_1s = o.meter.net.per_second(now, 1.0);
            s.net_rate_10s = o.meter.net.per_second(now, 10.0);
        }
        Some(s)
    }

}
