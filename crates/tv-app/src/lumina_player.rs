use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lumina_video_core::gpu_video::{ColorParams, Placement, VideoRenderer, VideoTexture};
use lumina_video_core::media_info::{AspectMode, MediaInfo, SubtitleKind};
use lumina_video_core::player::CorePlayer;
use lumina_video_core::video::{PixelFormat, VideoState};
use glass_bench_render::Gpu;
use glass_bench_render::dovi::{DoviMapper, DoviParams};
use glass_bench_render::tonemap::{ToneMapper, ToneParams};

use crate::deinterlace::Deinterlacer;
use tv_core::audio_desc::PmtAudio;
use crate::lumina_deint::DeintState;
use crate::player::{
    Aspect, ChapterMark, DeinterlaceReading, PipelineReading, Player, PlayerEvent, QualityVariant,
    Track,
};

fn tv_colour_from_decoder(c: &lumina_video_core::colour::ColourInfo) -> Option<tv_core::colour::ColourInfo> {
    use lumina_video_core::colour::Transfer;
    let range = match c.transfer {
        Transfer::Pq => tv_core::colour::VideoRange::Hdr10,
        Transfer::Hlg => tv_core::colour::VideoRange::Hlg,
        _ => return None,
    };
    let mut out = tv_core::colour::ColourInfo::new(range);
    out.mastering = c.mastering.map(|m| tv_core::colour::MasteringDisplay {
        red: m.red,
        green: m.green,
        blue: m.blue,
        white: m.white,
        max_nits: m.max_nits,
        min_nits: m.min_nits,
    });
    out.light = c.content_light.map(|l| tv_core::colour::ContentLight {
        max_content_nits: l.max_cll as f32,
        max_frame_average_nits: l.max_fall as f32,
    });
    Some(out)
}

fn tone_params(colour: &tv_core::colour::ColourInfo) -> Option<ToneParams> {
    ToneParams::from_metadata(
        colour.output_transfer()?,
        colour
            .mastering
            .map(|m| (m.max_nits as f64, m.min_nits as f64)),
        colour.light.map(|l| l.max_content_nits as f64),
    )
}

#[derive(Clone, Copy, Default, Debug)]
pub struct PullStats {
    pub pulls: u64,
    pub frames: u64,
    pub pull_ns: u64,
    pub poll_frame_ns: u64,
    pub import_ns: u64,
}

impl PullStats {
    fn per_frame_ms(&self, ns: u64) -> f64 {
        if self.frames == 0 {
            0.0
        } else {
            ns as f64 / self.frames as f64 / 1e6
        }
    }

    pub fn pull_ms_per_frame(&self) -> f64 {
        self.per_frame_ms(self.pull_ns)
    }

    pub fn poll_frame_ms_per_frame(&self) -> f64 {
        self.per_frame_ms(self.poll_frame_ns)
    }

    pub fn import_ms_per_frame(&self) -> f64 {
        self.per_frame_ms(self.import_ns)
    }
}

struct Shared {
    renderer: VideoRenderer,
    tone_mapper: ToneMapper,
    tone: Option<ToneParams>,
    colour: Option<tv_core::colour::ColourInfo>,
    hdr_mapper: glass_bench_render::tonemap::HdrVideoMapper,
    dovi_mapper: DoviMapper,
    dovi: Option<DoviParams>,
    generation: u64,
    texture: Option<VideoTexture>,
    aspect: AspectMode,
    pixel_aspect: f32,
    deint: DeintState,
    facts: Option<tv_core::scan::StreamFacts>,
    pmt_audio: Vec<PmtAudio>,
    present: crate::play_metrics::VideoPresentMeter,
    serial: u64,
    epoch: Instant,
}

impl Shared {
    fn note_drawn(&mut self) {
        if self.texture.is_some() || self.deint.has_frames() {
            let now = self.epoch.elapsed().as_secs_f64();
            self.present.drawn(self.serial, now);
        }
    }
}

impl Shared {
    fn deinterlaced_now(&self) -> bool {
        self.tone.is_none() && self.deint.presenting()
    }
}

impl Shared {
    fn rpu_for_mapping(&self) -> Option<&DoviParams> {
        if self.colour.is_some_and(|c| c.maps_with_rpu()) {
            self.dovi.as_ref()
        } else {
            None
        }
    }
}

#[derive(Clone)]
pub struct LuminaLayer {
    gpu: Arc<Gpu>,
    shared: Arc<Mutex<Shared>>,
}

impl glass_bench_render::VideoLayer for LuminaLayer {
    fn draw_hdr(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        width: f32,
        height: f32,
        display_peak_nits: f32,
    ) -> bool {
        let mut s = self.shared.lock().unwrap();
        s.note_drawn();
        let (Some(texture), Some(tone)) = (&s.texture, &s.tone) else {
            return false;
        };
        if !matches!(texture.format(), PixelFormat::Nv12 | PixelFormat::P010) {
            return false;
        }
        let (w, h) = texture.dimensions();
        let (rect, crop) = lumina_video_core::media_info::place_video(
            w,
            h,
            s.pixel_aspect,
            width,
            height,
            s.aspect,
        );
        let mut params = *tone;
        params.display_peak_nits = display_peak_nits as f64;
        pass.set_viewport(rect.x, rect.y, rect.width, rect.height, 0.0, 1.0);
        let planes = texture.planes();
        if let Some(dovi) = s.rpu_for_mapping() {
            s.dovi_mapper.draw_hdr(
                &self.gpu.device,
                pass,
                &planes[0],
                &planes[1],
                dovi,
                display_peak_nits as f64,
                crop,
            );
            pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
            return true;
        }
        s.hdr_mapper.draw(
            &self.gpu.device,
            pass,
            &planes[0],
            &planes[1],
            &params,
            crop,
        );
        pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
        true
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, width: f32, height: f32) {
        let mut s = self.shared.lock().unwrap();
        s.note_drawn();
        let Some(texture) = s.texture.as_ref().or(s.deint.latest()) else {
            return;
        };
        if s.deinterlaced_now()
            && let Some((w, h)) = s.deint.dimensions()
        {
            let (rect, crop) = lumina_video_core::media_info::place_video(
                w,
                h,
                s.pixel_aspect,
                width,
                height,
                s.aspect,
            );
            pass.set_viewport(rect.x, rect.y, rect.width, rect.height, 0.0, 1.0);
            s.deint.engine.draw(&self.gpu.device, pass, crop);
            pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
            return;
        }
        if let Some(tone) = &s.tone
            && matches!(texture.format(), PixelFormat::Nv12 | PixelFormat::P010)
        {
            let (w, h) = texture.dimensions();
            let (rect, crop) = lumina_video_core::media_info::place_video(
                w,
                h,
                s.pixel_aspect,
                width,
                height,
                s.aspect,
            );
            pass.set_viewport(rect.x, rect.y, rect.width, rect.height, 0.0, 1.0);
            let planes = texture.planes();
            if let Some(dovi) = s.rpu_for_mapping() {
                s.dovi_mapper
                    .draw_sdr(&self.gpu.device, pass, &planes[0], &planes[1], dovi, crop);
                pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
                return;
            }
            s.tone_mapper
                .draw(&self.gpu.device, pass, &planes[0], &planes[1], tone, crop);
            pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
            return;
        }
        s.renderer.draw_placed(
            &self.gpu.queue,
            pass,
            texture,
            ColorParams {
                bt601: texture.dimensions().1 < 720,
                ..ColorParams::default()
            },
            Placement {
                mode: s.aspect,
                pixel_aspect: s.pixel_aspect,
                target_width: width,
                target_height: height,
            },
        );
    }
}

pub struct LuminaPlayer {
    gpu: Arc<Gpu>,
    shared: Arc<Mutex<Shared>>,
    core: Option<CorePlayer>,
    last_info: Option<MediaInfo>,
    last_kinds: Vec<PmtAudio>,
    opened_at: Option<Instant>,
    last_position_ms: i64,
    last_duration_ms: i64,
    last_paused: Option<bool>,
    last_buffering: i32,
    ended: bool,
    announced_ready: bool,
    pending_start: u32,
    gate: crate::jobs::Gate,
    deferred: Option<(String, u32)>,
    colour_declared: bool,
    last_frame_pts: Option<f64>,
    frame_interval: Option<f64>,
    dropped_frames: u64,
    volume: u32,
    muted: bool,
    audio_delay_ms: i32,
    stats: PullStats,
    last_pull_ms: f32,
    last_import_ms: f32,
    last_depth: u32,
    #[cfg(target_os = "linux")]
    radio: Option<crate::radio_player::RadioCore>,
    last_arrival: Option<Instant>,
    #[cfg(target_os = "linux")]
    tap: Option<crate::stream_tap::StreamTap>,
    pending: Option<Pending>,
    audio: Option<crate::audio_pipe::AudioPipe>,
    attempts: Option<Arc<crate::decoder_probe::Attempts>>,
    pin: crate::decoder_probe::Pin,
    url: Option<String>,
    clock: Option<lumina_video_core::audio::AudioHandle>,
    offset_trace: Option<crate::av_offset::AvOffsetTrace>,
    cadence_rate: Option<f32>,
}

type Opening = Result<crate::decoder_probe::Opened, String>;

struct Pending {
    cancel: Arc<std::sync::atomic::AtomicBool>,
    rx: std::sync::mpsc::Receiver<Opening>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

fn to_tracks(info: &MediaInfo, kinds: &[PmtAudio]) -> Vec<Track> {
    let mut out = Vec::new();
    for t in &info.audio_tracks {
        let mut track = Track::new(t.index as i64, "audio");
        track.lang = t.language.clone();
        track.title = t.title.clone();
        track.codec = t.codec.clone();
        track.channels = t.channels;
        track.default = t.default;
        let kind = tv_core::audio_desc::pid_of_track_id(&t.id)
            .and_then(|pid| kinds.iter().find(|k| k.pid == pid))
            .map(|k| k.kind);
        track.description = tv_core::audio_desc::is_audio_description(
            t.language.as_deref(),
            t.title.as_deref(),
            kind,
        );
        track.selected = info.selected_audio == Some(t.index);
        track.unavailable = t.unavailable.clone();
        track.sample_rate = t.sample_rate;
        track.bitrate = t.bitrate;
        out.push(track);
    }
    for t in &info.subtitle_tracks {
        if t.kind == SubtitleKind::Bitmap {
            continue;
        }
        let mut track = Track::new(t.index as i64, "sub");
        track.lang = t.language.clone();
        track.title = t.title.clone();
        track.codec = t.codec.clone();
        track.default = t.default;
        track.forced = t.forced;
        track.sdh = t.sdh;
        track.selected = info.selected_subtitle == Some(t.index);
        out.push(track);
    }
    out
}

fn to_mode(aspect: Aspect) -> AspectMode {
    match aspect {
        Aspect::Fit => AspectMode::Fit,
        Aspect::Fill => AspectMode::Fill,
        Aspect::Stretch => AspectMode::Stretch,
    }
}

impl LuminaPlayer {
    pub fn new(gpu: Arc<Gpu>, target_format: wgpu::TextureFormat) -> LuminaPlayer {
        let renderer = VideoRenderer::new(&gpu.device, target_format)
            .expect("the scene format is not sRGB, so the video renderer accepts it");
        let tone_mapper = ToneMapper::new(&gpu.device, target_format);
        let hdr_mapper = glass_bench_render::tonemap::HdrVideoMapper::new(&gpu.device);
        let dovi_mapper = DoviMapper::new(&gpu.device, target_format);
        let deint = DeintState::new(Deinterlacer::new(&gpu.device, target_format));
        LuminaPlayer {
            gpu,
            shared: Arc::new(Mutex::new(Shared {
                renderer,
                tone_mapper,
                tone: None,
                colour: None,
                hdr_mapper,
                dovi_mapper,
                dovi: None,
                generation: 0,
                texture: None,
                aspect: AspectMode::Fit,
                pixel_aspect: 1.0,
                deint,
                facts: None,
                pmt_audio: Vec::new(),
                present: Default::default(),
                serial: 0,
                epoch: Instant::now(),
            })),
            core: None,
            last_info: None,
            last_kinds: Vec::new(),
            opened_at: None,
            last_position_ms: -1,
            last_duration_ms: -1,
            last_paused: None,
            last_buffering: -1,
            ended: false,
            announced_ready: false,
            pending_start: 0,
            gate: crate::jobs::Gate::default(),
            deferred: None,
            colour_declared: false,
            last_frame_pts: None,
            frame_interval: None,
            dropped_frames: 0,
            volume: 100,
            muted: false,
            audio_delay_ms: 0,
            stats: PullStats::default(),
            last_pull_ms: 0.0,
            last_import_ms: 0.0,
            last_depth: 0,
            #[cfg(target_os = "linux")]
            radio: None,
            last_arrival: None,
            #[cfg(target_os = "linux")]
            tap: None,
            pending: None,
            audio: None,
            attempts: None,
            pin: crate::decoder_probe::Pin::Any,
            url: None,
            clock: None,
            offset_trace: None,
            cadence_rate: None,
        }
    }

    pub fn stats(&self) -> PullStats {
        self.stats
    }

    fn open(&mut self, url: &str, start_secs: u32) {
        let url = if url.contains("://") {
            url.to_string()
        } else {
            format!("file://{url}")
        };
        self.probe_colour(&url);
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let (thread_url, thread_cancel, pin) = (url.clone(), cancel.clone(), self.pin.clone());
        std::thread::Builder::new()
            .name("tvbench-open".into())
            .spawn(move || {
                let opened = crate::decoder_probe::open_pinned(&thread_url, &pin, thread_cancel);
                let _ = tx.send(opened);
                crate::wake::notify();
            })
            .ok();
        self.pending = Some(Pending { cancel, rx });
        self.url = Some(url.clone());
        self.clock = None;
        self.offset_trace = std::env::var_os("TVBENCH_TRACE_LOOP")
            .is_some()
            .then(crate::av_offset::AvOffsetTrace::default);
        self.attempts = None;
        #[cfg(target_os = "linux")]
        {
            crate::audio_probe::reset();
            self.tap = crate::stream_tap::is_live_satip(&url)
                .then(|| crate::stream_tap::StreamTap::start(&url))
                .flatten();
        }
        {
            let mut s = self.shared.lock().unwrap();
            s.texture = None;
            s.present.reset();
        }
        self.last_info = None;
        self.last_kinds.clear();
        self.opened_at = None;
        self.last_position_ms = -1;
        self.last_frame_pts = None;
        self.frame_interval = None;
        self.cadence_rate = None;
        self.dropped_frames = 0;
        self.last_duration_ms = -1;
        self.last_paused = None;
        self.last_buffering = -1;
        self.ended = false;
        self.announced_ready = false;
        self.pending_start = start_secs;
    }

    fn open_when_clear(&mut self) {
        if self.gate.is_clear()
            && let Some((url, at)) = self.deferred.take()
        {
            self.open(&url, at);
        }
    }

    fn finish_open(&mut self) -> Option<String> {
        let opened = match self.pending.as_ref()?.rx.try_recv() {
            Ok(o) => o,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("the decoder thread stopped".to_string())
            }
        };
        if let Some(mut p) = self.pending.take() {
            p.cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        }
        let opened = match opened {
            Ok(o) => o,
            Err(e) => return Some(e),
        };
        let crate::decoder_probe::Opened {
            decoder,
            providers,
            attempts,
        } = opened;
        self.attempts = Some(attempts);
        self.opened_at = Some(Instant::now());
        let url = self.url.clone().unwrap_or_default();
        let media = lumina_video_core::video::VideoDecoderBackend::media_info(&decoder);
        let video_origin = decoder.container().origin();
        let stream_colour = decoder.colour().and_then(|c| tv_colour_from_decoder(&c));
        if let Some(colour) = stream_colour {
            let mut s = self.shared.lock().unwrap();
            if s.colour.is_none() {
                s.tone = tone_params(&colour);
                s.colour = Some(colour);
            }
        }
        let mut core = CorePlayer::with_decoder(url.clone(), Box::new(decoder));
        core.set_audio_buffer_policy(lumina_video_core::audio_buffer::AudioBufferPolicy::from_history_file(
            Some(&crate::config::audio_buffer_history_file(&crate::config::config_dir())),
        ));
        let handle = lumina_video_core::audio::AudioHandle::new();
        handle.set_volume(self.volume);
        handle.set_muted(self.muted);
        core.set_audio_handle(handle.clone());
        self.clock = Some(handle.clone());
        core.scheduler_mut().set_audio_handle(handle.clone());
        #[cfg(target_os = "linux")]
        {
            crate::audio_probe::reset();
            self.audio = Some(crate::audio_pipe::AudioPipe::start(
                &url,
                providers,
                handle,
                media,
                crate::audio_pipe::Settings {
                    follow_video_clock: true,
                    relative: true,
                    origin: Some(video_origin),
                },
            ));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (providers, handle, media);
        self.core = Some(core);
        None
    }

    pub fn layer(&self) -> LuminaLayer {
        LuminaLayer {
            gpu: self.gpu.clone(),
            shared: self.shared.clone(),
        }
    }

    pub fn has_frame(&self) -> bool {
        let s = self.shared.lock().unwrap();
        s.texture.is_some() || s.deint.has_frames()
    }

    pub fn rpu_profile(&self) -> Option<u8> {
        self.shared.lock().unwrap().dovi.as_ref().map(|d| d.profile)
    }

    pub fn frame_size(&self) -> Option<(u32, u32)> {
        let s = self.shared.lock().unwrap();
        s.texture
            .as_ref()
            .map(|t| t.dimensions())
            .or_else(|| s.deint.dimensions())
    }

    pub fn frame_format(&self) -> Option<PixelFormat> {
        self.shared.lock().unwrap().texture.as_ref().map(|t| t.format())
    }

    pub fn is_zero_copy(&self) -> bool {
        self.shared
            .lock()
            .unwrap()
            .texture
            .as_ref()
            .is_some_and(|t| t.is_zero_copy())
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, width: f32, height: f32) {
        glass_bench_render::VideoLayer::draw(&self.layer(), pass, width, height);
    }

    pub fn last_frame_pts(&self) -> f64 {
        self.last_frame_pts.unwrap_or(0.0)
    }

    pub fn pull_frame(&mut self) {
        let Some(core) = self.core.as_mut() else {
            return;
        };
        let started = std::time::Instant::now();
        let depth_before = core.frame_queue().len() as u32;
        let newest = core.poll_new_frame();
        core.sync_metadata_from_decode_thread();
        if self.cadence_rate.is_none()
            && let Some(fps) = core.frame_rate().filter(|f| *f > 1.0)
        {
            self.cadence_rate = Some(fps);
            self.shared.lock().unwrap().present.set_source_fps(Some(fps));
        }
        let polled = started.elapsed();
        self.stats.pulls += 1;
        self.stats.poll_frame_ns += polled.as_nanos() as u64;
        if let Some(frame) = newest {
            let pts = frame.pts.as_secs_f64();
            if self.frame_interval.is_none() {
                self.frame_interval = core
                    .frame_rate()
                    .filter(|f| *f > 1.0)
                    .map(|f| 1.0 / f as f64);
            }
            self.count_dropped(pts);
            self.last_frame_pts = Some(pts);
            if let (Some(trace), Some(clock)) = (self.offset_trace.as_mut(), self.clock.as_ref()) {
                let audio = clock.position_for_sync();
                if !audio.is_zero()
                    && let Some(line) =
                        trace.note(crate::av_offset::offset_ms(frame.pts, audio), Instant::now())
                {
                    log::info!("{line}");
                }
            }
            let imported = std::time::Instant::now();
            let mut s = self.shared.lock().unwrap();
            let wants_deint = s.tone.is_none() && s.deint.candidate();
            let reuse = if wants_deint {
                s.deint.spare()
            } else {
                if s.deint.has_frames() {
                    s.deint.clear();
                }
                s.texture.take()
            };
            match s
                .renderer
                .import_frame(&self.gpu.device, &self.gpu.queue, &frame.frame, reuse)
            {
                Ok(t) if wants_deint && DeintState::supports(t.format()) => {
                    let gap = self.last_arrival.map(|a| a.elapsed());
                    s.texture = None;
                    s.deint
                        .frame_in(&self.gpu.device, &self.gpu.queue, t, gap, Instant::now());
                    self.last_arrival = Some(Instant::now());
                }
                Ok(t) => {
                    s.deint.clear();
                    s.texture = Some(t);
                    self.last_arrival = Some(Instant::now());
                }
                Err(e) => log::warn!("video frame import failed: {e}"),
            }
            self.stats.frames += 1;
            s.serial += 1;
            self.stats.import_ns += imported.elapsed().as_nanos() as u64;
            self.last_import_ms = imported.elapsed().as_secs_f32() * 1000.0;
            self.last_pull_ms = started.elapsed().as_secs_f32() * 1000.0;
            self.last_depth = depth_before;
        }
        {
            let mut s = self.shared.lock().unwrap();
            if s.deint.second_field_due(Instant::now()) {
                s.deint.second_field(&self.gpu.device, &self.gpu.queue);
                s.serial += 1;
            }
        }
        self.stats.pull_ns += started.elapsed().as_nanos() as u64;
    }

    pub fn embedded_subtitle_text(&self, position_secs: f64) -> Option<String> {
        self.core
            .as_ref()
            .and_then(|c| c.embedded_subtitle_at(Duration::from_secs_f64(position_secs.max(0.0))))
    }

    fn count_dropped(&mut self, pts: f64) {
        let (Some(last), Some(interval)) = (self.last_frame_pts, self.frame_interval) else {
            return;
        };
        let gap = pts - last;
        if gap > interval * 1.5 && gap < interval * 20.0 {
            self.dropped_frames += (gap / interval).round() as u64 - 1;
        }
    }
}

impl LuminaPlayer {
    pub fn shared_handles(&self) -> usize {
        Arc::strong_count(&self.shared)
    }

    fn probe_colour(&mut self, url: &str) {
        let (generation, declared) = {
            let mut s = self.shared.lock().unwrap();
            s.generation += 1;
            if !self.colour_declared {
                s.tone = None;
                s.colour = None;
            }
            s.dovi = None;
            s.deint.reset_stream();
            s.facts = None;
            s.pmt_audio.clear();
            (s.generation, s.colour)
        };
        #[cfg(target_os = "linux")]
        {
            let shared = Arc::downgrade(&self.shared);
            let url = url.to_string();
            let scan_shared = Arc::downgrade(&self.shared);
            let scan_url = url.clone();
            std::thread::spawn(move || {
                let scanned = crate::scan_probe::probe(&scan_url, Duration::from_secs(8));
                let Some(scan_shared) = scan_shared.upgrade() else {
                    return;
                };
                let mut s = scan_shared.lock().unwrap();
                if s.generation == generation
                    && let Some(scanned) = scanned
                {
                    s.deint.stream = scanned.facts.interlace;
                    s.facts = Some(scanned.facts);
                    s.pmt_audio = scanned.audio;
                }
            });
            std::thread::spawn(move || {
                if declared.is_some_and(|c| c.maps_with_rpu()) {
                    let rpu = crate::colour_probe::probe_rpu(&url, Duration::from_secs(10));
                    let Some(shared) = shared.upgrade() else {
                        return;
                    };
                    let mut s = shared.lock().unwrap();
                    if s.generation == generation {
                        if let Some(rpu) = &rpu {
                            s.tone = Some(rpu.tone());
                        }
                        s.dovi = rpu;
                    }
                    return;
                }
                let (colour, decoded) =
                    crate::colour_probe::probe_with_caps(&url, Duration::from_secs(10));
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                {
                    let mut s = shared.lock().unwrap();
                    if s.generation != generation {
                        return;
                    }
                    s.deint.decoded = decoded;
                    if let Some(colour) = colour {
                        s.tone = tone_params(&colour);
                        s.colour = Some(colour);
                    }
                }
            });
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (url, generation, declared);
    }
}

impl Player for LuminaPlayer {
    fn set_refresh_hz(&mut self, hz: f32) {
        self.shared.lock().unwrap().present.set_refresh_hz(hz);
    }
    #[cfg(target_os = "linux")]
    fn start_audio_only(&mut self, url: &str, _start_secs: u32) -> Result<(), String> {
        self.stop();
        self.radio = Some(crate::radio_player::RadioCore::start(url, self.volume, self.muted)?);
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn audio_reading(&self) -> Option<crate::player::AudioReading> {
        self.radio.as_ref().map(|r| r.reading())
    }

    fn start(&mut self, url: &str, start_secs: u32) -> Result<(), String> {
        self.stop();
        if self.gate.is_clear() {
            self.open(url, start_secs);
        } else {
            self.deferred = Some((url.to_string(), start_secs));
        }
        Ok(())
    }

    fn toggle_pause(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(r) = self.radio.as_mut() {
            r.toggle_pause();
            return;
        }
        if let Some(core) = self.core.as_mut() {
            if core.is_playback_requested() {
                core.pause();
                if let Some(a) = self.audio.as_ref() {
                    a.pause();
                }
            } else {
                core.play();
                if let Some(a) = self.audio.as_ref() {
                    a.play();
                }
            }
        }
    }

    fn seek(&mut self, delta_secs: f64) {
        let Some(core) = self.core.as_ref() else {
            return;
        };
        let target = (core.position().as_secs_f64() + delta_secs).max(0.0);
        self.seek_to(target);
    }

    fn seek_to(&mut self, secs: f64) {
        if let Some(core) = self.core.as_mut() {
            let mut target = secs.max(0.0);
            if let Some(d) = core.duration() {
                target = target.min((d.as_secs_f64() - 0.5).max(0.0));
            }
            core.seek(Duration::from_secs_f64(target));
            if let Some(a) = self.audio.as_ref() {
                a.seek(Duration::from_secs_f64(target));
            }
            self.last_frame_pts = None;
        }
    }

    fn set_audio(&mut self, id: i64) {
        if let Some(a) = self.audio.as_ref() {
            a.select(id as u32);
        }
    }

    fn set_subtitle(&mut self, id: Option<i64>) {
        if let Some(core) = self.core.as_mut() {
            core.select_subtitle_track(id.map(|i| i as u32));
            if id.is_some()
                && core
                    .decode_path()
                    .is_some_and(|p| p.is_software())
            {
                let at = self
                    .last_frame_pts
                    .map(Duration::from_secs_f64)
                    .unwrap_or_else(|| core.position());
                core.seek(at);
                if let Some(a) = self.audio.as_ref() {
                    a.seek(at);
                }
            }
        }
    }

    fn set_volume(&mut self, percent: u32) {
        self.volume = percent.min(100);
        #[cfg(target_os = "linux")]
        if let Some(r) = self.radio.as_ref() {
            r.set_volume(self.volume);
        }
        if let Some(core) = self.core.as_mut() {
            core.set_volume(self.volume);
        }
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        #[cfg(target_os = "linux")]
        if let Some(r) = self.radio.as_ref() {
            r.set_muted(muted);
        }
        if let Some(core) = self.core.as_mut() {
            core.set_muted(muted);
        }
    }

    fn set_audio_target(&mut self, target: &tv_core::audio::settings::SinkTarget, channels: u32) {
        #[cfg(target_os = "linux")]
        crate::audio_sink::install(crate::audio_sink::choice_for(target, self.audio_delay_ms));
        let _ = channels;
        #[cfg(not(target_os = "linux"))]
        let _ = target;
    }

    fn set_audio_output(&mut self, device: Option<&str>, channels: u32) {
        #[cfg(target_os = "linux")]
        crate::audio_sink::install(crate::audio_sink::SinkChoice {
            device: device.map(crate::audio_out::playable_device),
            delay_ms: self.audio_delay_ms,
        });
        let _ = channels;
        #[cfg(not(target_os = "linux"))]
        let _ = device;
    }

    fn set_audio_delay_ms(&mut self, ms: i32) {
        self.audio_delay_ms = ms;
        #[cfg(target_os = "linux")]
        crate::audio_sink::apply_delay(ms);
    }

    fn set_speed(&mut self, speed: f32) {
        if let Some(core) = self.core.as_mut() {
            core.set_speed(speed);
        }
        if let Some(a) = self.audio.as_ref()
            && (0.25..=4.0).contains(&speed)
        {
            a.set_speed(speed);
        }
    }

    fn set_aspect(&mut self, aspect: Aspect) {
        self.shared.lock().unwrap().aspect = to_mode(aspect);
    }

    fn set_colour(&mut self, colour: Option<tv_core::colour::ColourInfo>) {
        self.colour_declared = colour.is_some();
        let mut s = self.shared.lock().unwrap();
        s.tone = colour.as_ref().and_then(tone_params);
        s.colour = colour;
    }

    fn colour(&self) -> Option<tv_core::colour::ColourInfo> {
        self.shared.lock().unwrap().colour
    }

    fn counters(&self) -> crate::player::PlayerCounters {
        crate::player::PlayerCounters {
            frames_decoded: self.stats.frames,
            pull_ms: self.last_pull_ms,
            upload_ms: self.last_import_ms,
            queue_depth: self.last_depth,
            src_fps: self
                .core
                .as_ref()
                .and_then(|c| c.frame_rate())
                .filter(|f| *f > 1.0),
        }
    }

    fn reading(&self) -> PipelineReading {
        let mut out = PipelineReading::default();
        if let Some(core) = self.core.as_ref() {
            out.decoded_size = core.dimensions();
            let metrics = core.sync_metrics_snapshot();
            out.fps = Some(metrics.current_fps).filter(|f| *f > 0.0);
            out.late_frames = Some(metrics.steady_out_of_sync_count);
            out.dropped_frames = Some(self.dropped_frames);
            out.buffer_percent = Some(core.buffering_percent());
            #[cfg(target_os = "linux")]
            {
                let tap = self.tap.as_ref().map(|t| t.reading());
                let stall = self.clock.as_ref().and_then(|c| {
                    crate::audio_probe::clock_stall(
                        c.samples_played(),
                        core.position(),
                        crate::audio_sink::live().as_ref().map(|l| l.device.as_str()),
                        crate::audio_sink::last_error().as_deref(),
                    )
                });
                let health = crate::audio_probe::health(
                    Some(metrics.current_drift_us),
                    out.fps,
                    core.frame_rate(),
                    tap.as_ref(),
                    stall,
                );
                crate::audio_probe::trace(&health);
                out.audio_health = Some(health);
            }
        }
        #[cfg(target_os = "linux")]
        {
            out.decoder = self.core.as_ref().and_then(|c| c.decode_path()).map(|info| {
                crate::decoder_probe::pick_of(
                    &info,
                    self.attempts.as_ref().map(|a| a.list()).unwrap_or_default(),
                )
            });
            out.sink_caps = crate::audio_sink::live()
                .map(|l| format!("audio/x-raw, channels=(int)2, device={}", l.device));
        }
        out.sink_max_channels = Some(2);
        let s = self.shared.lock().unwrap();
        out.facts = s.facts.clone();
        out.shown = s.present.reading(self.stats.frames);
        out.scan = (s.facts.is_some() || s.deint.decoded.is_some()).then(|| s.deint.interlace());
        out.deinterlaced = s.deinterlaced_now().then(|| DeinterlaceReading {
            method: match s.deint.last_pass() {
                Some(tv_core::deinterlace::Pass::Bob) => "bob",
                _ => "motion adaptive",
            },
            cost_ms: s.deint.adaptive_cost_ms(),
            frame_fps: s.deint.frame_rate().unwrap_or(0.0),
        });
        if s.deinterlaced_now() {
            out.fps =
                tv_core::deinterlace::presented_rate(s.deint.field_rate(), s.deint.frame_rate());
        }
        out
    }

    fn opened_at(&self) -> Option<Instant> {
        self.opened_at
    }

    fn stream_marks(&self) -> Option<crate::zap_stages::StreamMarks> {
        self.tap.as_ref().map(|t| t.marks())
    }

    fn set_deinterlace(&mut self, settings: tv_core::deinterlace::Settings) {
        self.shared.lock().unwrap().deint.set_settings(settings);
    }

    fn decode_options(
        &self,
        need: &tv_core::media_policy::decode_attempts::StreamNeed,
    ) -> tv_core::media_policy::decode_attempts::DecodeOptions {
        #[cfg(target_os = "linux")]
        {
            crate::decoder_probe::options_for(need)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = need;
            tv_core::media_policy::decode_attempts::DecodeOptions::default()
        }
    }

    fn pin_decoder(
        &mut self,
        candidate: Option<&tv_core::media_policy::decode_attempts::DecodeCandidate>,
    ) -> Result<(), String> {
        self.pin = crate::decoder_probe::pin_of(candidate)?;
        Ok(())
    }

    fn set_variant(&mut self, index: Option<u32>) {
        if let Some(core) = self.core.as_mut() {
            core.select_variant(index);
        }
    }

    fn embedded_subtitle(&self, position_secs: f64) -> Option<String> {
        self.embedded_subtitle_text(position_secs)
    }

    fn stop(&mut self) {
        self.deferred = None;
        self.pending = None;
        #[cfg(target_os = "linux")]
        {
            if let Some(r) = self.radio.take() {
                self.gate.close(r);
            }
        }
        if let Some(a) = self.audio.take() {
            self.gate.close(a);
        }
        if let Some(core) = self.core.take() {
            self.gate.close(core);
        }
        #[cfg(target_os = "linux")]
        {
            self.tap = None;
        }
        self.shared.lock().unwrap().texture = None;
    }

    fn poll(&mut self) -> Vec<PlayerEvent> {
        self.open_when_clear();
        #[cfg(target_os = "linux")]
        if let Some(r) = self.radio.as_mut() {
            return r.poll();
        }
        let mut out = Vec::new();
        if let Some(e) = self.finish_open() {
            out.push(PlayerEvent::Failed(e));
            return out;
        }
        let Some(core) = self.core.as_mut() else {
            return out;
        };
        if let Some(why) = crate::diag::take_gpu_failure() {
            if let Some(a) = self.audio.take() {
                self.gate.close(a);
            }
            if let Some(core) = self.core.take() {
                self.gate.close(core);
            }
            self.shared.lock().unwrap().texture = None;
            out.push(PlayerEvent::Failed(format!("The graphics driver rejected the picture: {why}")));
            return out;
        }
        if let VideoState::Error(e) = core.state() {
            let msg = e.to_string();
            if let Some(a) = self.audio.take() {
                self.gate.close(a);
            }
            if let Some(core) = self.core.take() {
                self.gate.close(core);
            }
            out.push(PlayerEvent::Failed(msg));
            return out;
        }
        if !self.announced_ready {
            self.announced_ready = true;
            let start = self.pending_start;
            if start > 0 {
                core.seek(Duration::from_secs(start as u64));
                if let Some(a) = self.audio.as_ref() {
                    a.seek(Duration::from_secs(start as u64));
                }
            }
            core.play();
            if let Some(a) = self.audio.as_ref() {
                a.play();
            }
        }
        self.pull_frame();
        let Some(core) = self.core.as_mut() else {
            return out;
        };

        let duration = core
            .duration()
            .or_else(|| core.metadata().and_then(|m| m.duration));
        if let Some(d) = duration {
            let ms = (d.as_secs_f64() * 1000.0) as i64;
            if ms != self.last_duration_ms {
                self.last_duration_ms = ms;
                out.push(PlayerEvent::Duration(d.as_secs_f64()));
            }
        }
        if let Some(meta) = core.metadata() {
            self.shared.lock().unwrap().pixel_aspect = meta.pixel_aspect_ratio;
        }
        let pos = self
            .last_frame_pts
            .unwrap_or_else(|| core.position().as_secs_f64());
        let pos_ms = (pos * 1000.0) as i64;
        if pos_ms != self.last_position_ms && (core.is_playing() || self.last_position_ms < 0) {
            self.last_position_ms = pos_ms;
            out.push(PlayerEvent::Position(pos));
        }
        let paused = !core.is_playback_requested();
        if self.last_paused != Some(paused) {
            self.last_paused = Some(paused);
            out.push(PlayerEvent::Paused(paused));
        }
        let buffering = core.buffering_percent();
        if buffering != self.last_buffering {
            self.last_buffering = buffering;
            out.push(PlayerEvent::Buffering(buffering));
        }
        let info = core.media_info();
        let kinds = self.shared.lock().unwrap().pmt_audio.clone();
        if self.last_info.as_ref() != Some(&info) || self.last_kinds != kinds {
            let previous = self.last_info.replace(info.clone());
            let previous_kinds = std::mem::replace(&mut self.last_kinds, kinds.clone());
            let tracks = to_tracks(&info, &kinds);
            if previous.as_ref().map(|p| to_tracks(p, &previous_kinds)).as_ref() != Some(&tracks) {
                out.push(PlayerEvent::Tracks(tracks));
            }
            if previous.as_ref().map(|p| &p.chapters) != Some(&info.chapters) {
                out.push(PlayerEvent::Chapters(
                    info.chapters
                        .iter()
                        .map(|c| ChapterMark {
                            start_secs: c.start.as_secs_f64(),
                            title: c.title.clone(),
                        })
                        .collect(),
                ));
            }
            if previous.as_ref().map(|p| (&p.variants, p.selected_variant))
                != Some((&info.variants, info.selected_variant))
            {
                out.push(PlayerEvent::Variants(
                    info.variants
                        .iter()
                        .map(|v| QualityVariant {
                            index: v.index,
                            bitrate: v.bitrate,
                            width: v.width,
                            height: v.height,
                        })
                        .collect(),
                    info.selected_variant,
                ));
            }
        }
        if !self.ended
            && (core.is_eos() && core.is_queue_empty() || *core.state() == VideoState::Ended)
        {
            self.ended = true;
            out.push(PlayerEvent::Ended { finished: true });
            if let Some(a) = self.audio.take() {
                self.gate.close(a);
            }
            if let Some(core) = self.core.take() {
                self.gate.close(core);
            }
            self.shared.lock().unwrap().texture = None;
        }
        out
    }

    fn is_running(&self) -> bool {
        #[cfg(target_os = "linux")]
        if self.radio.is_some() {
            return true;
        }
        self.core.is_some() || self.deferred.is_some() || self.pending.is_some()
    }
}
