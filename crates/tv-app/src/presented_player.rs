use std::collections::VecDeque;
use std::sync::Arc;

use hwmedia::{
    AudioDecoderConfig, Backend, Chunk, ClockOwner, Codec, Event, FlushId, Media, PresentEvent,
    PresentTarget, PresentedAudioDecoder, PresentedAudioDecoderConfig, PresentedVideoDecoder,
    PresentedVideoDecoderConfig, SubmitError, VideoDecoderConfig,
};

use crate::demux::{DemuxOpener, Demuxer, MediaInfo, Packet, PacketKind, hw_codec};
use crate::player::{Aspect, AudioReading, Player, PlayerEvent, PipelineReading, Track};

pub const PRESENTED_LABEL: &str = "Presented by the TV";
pub const PACKETS_PER_POLL: usize = 64;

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
    pub video_codec: String,
    pub size: (u32, u32),
    pub audio_codec: Option<String>,
}

impl PresentedReading {
    pub fn decoder_text(&self) -> String {
        format!(
            "{PRESENTED_LABEL}, {} {}x{}",
            self.video_codec, self.size.0, self.size.1
        )
    }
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
    video: Box<PresentedVideoDecoder>,
    audio: Option<Box<PresentedAudioDecoder>>,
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
        }
    }

    pub fn rect_watch(&self) -> Arc<std::sync::Mutex<VideoRect>> {
        self.watch.clone()
    }

    pub fn video_target(&self) -> Option<PresentTarget> {
        self.open.as_ref().map(|o| o.video.target().clone())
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

    fn check_codecs(&self, info: &MediaInfo) -> Result<(Codec, Option<Codec>), String> {
        let caps = self.backend.capabilities();
        let Some(video) = &info.video else {
            return Err("This file has no video the TV decoder can show".into());
        };
        let vc = hw_codec(&video.codec);
        if !caps.can_present(Media::Video, &vc) {
            return Err(format!(
                "This TV cannot decode {} video itself, and the app does not decode video on this TV",
                crate::playback_info::video_codec_name(&video.codec)
            ));
        }
        let ac = match info.selected() {
            Some(a) => {
                let ac = hw_codec(&a.codec);
                if !caps.can_present(Media::Audio, &ac) {
                    return Err(format!(
                        "This TV cannot play {} audio itself, pick another audio track",
                        a.codec.to_uppercase()
                    ));
                }
                Some(ac)
            }
            None => None,
        };
        Ok((vc, ac))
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

    fn begin(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        let demux = self.opener.open(url, start_secs as f64)?;
        let info = demux.info().clone();
        let (vc, ac) = self.check_codecs(&info)?;
        let v = info.video.clone().ok_or("no video")?;
        let video = self
            .backend
            .open_presented_video_decoder(PresentedVideoDecoderConfig {
                decoder: VideoDecoderConfig {
                    codec: vc,
                    width: v.width,
                    height: v.height,
                    bit_depth: v.bit_depth,
                    side_data: v.side_data.clone(),
                    ..Default::default()
                },
                target: layer(&self.window, self.rect),
                clock: ClockOwner::Platform,
            })
            .map_err(|e| e.to_string())?;
        let audio = match ac {
            Some(c) => Some(self.open_audio(&info, c)?),
            None => None,
        };
        self.reading = PipelineReading {
            decoded_size: Some((v.width, v.height)),
            fps: None,
            presented: Some(PresentedReading {
                video_codec: crate::playback_info::video_codec_name(&v.codec),
                size: (v.width, v.height),
                audio_codec: info.selected().map(|a| a.codec.clone()),
            }),
            ..PipelineReading::default()
        };
        self.events.clear();
        self.events.push_back(PlayerEvent::Duration(info.duration_secs));
        self.events.push_back(PlayerEvent::Tracks(Self::tracks(&info)));
        self.open = Some(Open {
            demux,
            video,
            audio,
            video_flush: None,
            audio_flush: None,
            video_ended: false,
            audio_ended: false,
            held: None,
            demux_done: false,
            first_presented: false,
            position_us: start_secs as i64 * 1_000_000,
            paused: false,
            announced: false,
        });
        self.running = true;
        self.note(format!(
            "opened {} {}x{} on layer {:?}",
            v.codec, v.width, v.height, self.rect
        ));
        Ok(())
    }

    fn close(&mut self) {
        if let Some(mut o) = self.open.take() {
            o.video.close();
            if let Some(a) = o.audio.as_mut() {
                a.close();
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
        let target: &mut dyn hwmedia::Instance<Input = Chunk, Output = PresentEvent> =
            match (packet.kind, o.audio.as_mut()) {
                (PacketKind::Video, _) => &mut *o.video,
                (PacketKind::Audio, Some(a)) => &mut **a,
                (PacketKind::Audio, None) => return Ok(None),
            };
        match target.submit(packet.chunk.clone()) {
            Ok(()) => Ok(None),
            Err(SubmitError::Full(_)) => Ok(Some(packet)),
            Err(SubmitError::Failed(e, _)) => Err(e.to_string()),
        }
    }

    fn pump(&mut self) -> Result<(), String> {
        let Some(o) = self.open.as_mut() else {
            return Ok(());
        };
        if o.paused {
            return Ok(());
        }
        for _ in 0..PACKETS_PER_POLL {
            if o.demux_done {
                break;
            }
            let packet = match o.held.take() {
                Some(p) => p,
                None => match o.demux.next()? {
                    Some(p) => p,
                    None => {
                        o.demux_done = true;
                        o.video_flush = Some(o.video.flush().map_err(|e| e.to_string())?);
                        if let Some(a) = o.audio.as_mut() {
                            o.audio_flush = Some(a.flush().map_err(|e| e.to_string())?);
                        } else {
                            o.audio_ended = true;
                        }
                        break;
                    }
                },
            };
            let video_pts = (packet.kind == PacketKind::Video).then_some(packet.chunk.pts_us);
            match Self::submit(o, packet)? {
                Some(back) => {
                    o.held = Some(back);
                    break;
                }
                None => {
                    if let Some(p) = video_pts {
                        o.position_us = p;
                    }
                }
            }
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<(), String> {
        let Some(o) = self.open.as_mut() else {
            return Ok(());
        };
        let mut out = Vec::new();
        while let Some(e) = o.video.poll() {
            out.push((true, e));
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
        let reset = o.video.reset().and_then(|()| match o.audio.as_mut() {
            Some(a) => a.reset(),
            None => Ok(()),
        });
        if let Err(e) = reset {
            self.fail(e.to_string());
            return;
        }
        o.held = None;
        o.demux_done = false;
        o.video_flush = None;
        o.audio_flush = None;
        o.video_ended = false;
        o.audio_ended = o.audio.is_none();
        o.first_presented = false;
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
        let codec = hw_codec(&info.codec);
        if !caps.can_present(Media::Audio, &codec) {
            self.events.push_back(PlayerEvent::Failed(format!(
                "This TV cannot play {} audio itself",
                info.codec.to_uppercase()
            )));
            return;
        }
        if let Err(e) = o.demux.select_audio(id) {
            self.fail(e);
            return;
        }
        let mut media = o.demux.info().clone();
        media.selected_audio = Some(id);
        let at = self.position_secs();
        match self.open_audio(&media, codec) {
            Ok(a) => {
                if let Some(o) = self.open.as_mut() {
                    if let Some(old) = o.audio.as_mut() {
                        old.close();
                    }
                    o.audio = Some(a);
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
        if let Some(o) = self.open.as_mut()
            && let Err(e) = o.video.set_target(target)
        {
            self.note(format!("set_target refused: {e}"));
        }
    }

    fn video_size(&self) -> Option<(u32, u32)> {
        self.reading.decoded_size
    }

    fn reading(&self) -> PipelineReading {
        self.reading.clone()
    }

    fn audio_reading(&self) -> Option<AudioReading> {
        None
    }

    fn prefer_software(&mut self, _on: bool) -> bool {
        false
    }
}
