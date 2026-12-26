use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glass_bench_render::Gpu;
use glass_bench_render::dovi::{DoviMapper, DoviParams};
use glass_bench_render::tonemap::{ToneMapper, ToneParams};
use lumina_video_core::gpu_video::{ColorParams, Placement, VideoRenderer, VideoTexture};
use lumina_video_core::media_info::{AspectMode, MediaInfo, SubtitleKind};
use lumina_video_core::player::CorePlayer;
use lumina_video_core::video::{PixelFormat, VideoState};

use crate::player::Player;
use lumina_video_core::audio_desc::PmtAudio;
use lumina_video_core::deinterlace::engine::Deinterlacer;
use lumina_video_core::deinterlace::state::DeintState;
use lumina_video_core::player_api::{
    Aspect, ChapterMark, DeinterlaceReading, PipelineReading, PlayerEvent, QualityVariant, Track,
    VideoRect,
};
use lumina_video_core::player_builder::{
    BuiltPlayer, PlayerBuilder, PlayerRoute, PresentedLayer, PresentedSession,
};

pub fn tv_colour_from_decoder(
    c: &lumina_video_core::colour::ColourInfo,
) -> Option<tv_core::colour::ColourInfo> {
    use lumina_video_core::colour::Transfer;
    let range = match c.transfer {
        Transfer::Pq => tv_core::colour::VideoRange::Hdr10,
        Transfer::Hlg => tv_core::colour::VideoRange::Hlg,
        _ => return None,
    };
    let mut out = tv_core::colour::ColourInfo::new(range);
    out.mastering = c.mastering.and_then(|m| {
        tv_core::colour::MasteringDisplay {
            red: m.red,
            green: m.green,
            blue: m.blue,
            white: m.white,
            max_nits: m.max_nits,
            min_nits: m.min_nits,
        }
        .declared()
    });
    out.light = c.content_light.and_then(|l| {
        tv_core::colour::ContentLight {
            max_content_nits: l.max_cll as f32,
            max_frame_average_nits: l.max_fall as f32,
        }
        .declared()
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
    facts: Option<lumina_video_core::stream_scan::StreamFacts>,
    pmt_audio: Vec<PmtAudio>,
    present: lumina_video_core::present_meter::VideoPresentMeter,
    serial: u64,
    epoch: Instant,
}

impl Shared {
    fn has_picture(&self) -> bool {
        self.texture.is_some() || self.deint.has_frames()
    }

    fn drop_picture(&mut self) {
        self.texture = None;
        self.deint.clear();
    }

    fn note_drawn(&mut self) {
        if self.has_picture() {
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
    fn active(&self) -> bool {
        self.shared.lock().unwrap().has_picture()
    }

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
        s.draw_unmapped(&self.gpu, pass, texture, s.aspect, (width, height));
    }
}

impl Shared {
    fn draw_unmapped(
        &self,
        gpu: &Gpu,
        pass: &mut wgpu::RenderPass<'_>,
        texture: &VideoTexture,
        mode: AspectMode,
        (target_width, target_height): (f32, f32),
    ) {
        self.renderer.draw_placed(
            &gpu.queue,
            pass,
            texture,
            ColorParams {
                bt601: texture.dimensions().1 < 720,
                ..ColorParams::default()
            },
            Placement {
                mode,
                pixel_aspect: self.pixel_aspect,
                target_width,
                target_height,
            },
        );
    }
}

impl LuminaLayer {
    pub fn draw_source(&self, pass: &mut wgpu::RenderPass<'_>, width: f32, height: f32) {
        let s = self.shared.lock().unwrap();
        if let Some(texture) = s.texture.as_ref().or(s.deint.latest()) {
            s.draw_unmapped(
                &self.gpu,
                pass,
                texture,
                AspectMode::Stretch,
                (width, height),
            );
        }
    }

    pub fn tone(&self) -> Option<ToneParams> {
        self.shared.lock().unwrap().tone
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
    radio: Option<lumina_video_core::audio_only::AudioOnly>,
    radio_state: RadioState,
    last_arrival: Option<Instant>,
    tap: Option<lumina_video_core::metrics::stream_tap::StreamTap>,
    pending: Option<Pending>,
    pin: lumina_video_core::decode_open::Pin,
    url: Option<String>,
    clock: Option<lumina_video_core::audio::AudioHandle>,
    offset_trace: Option<lumina_video_core::metrics::av_offset::AvOffsetTrace>,
    cadence_rate: Option<f32>,
    layer: Option<PresentedLayer>,
    layer_route: bool,
    audio_target: Option<tv_core::audio::settings::SinkTarget>,
    session: Option<PresentedSession>,
    preference: lumina_video_core::audio_policy::OutputPreference,
    aspect: Aspect,
    rect: Option<VideoRect>,
    open_error: Option<String>,
    bitstream: Option<lumina_video_core::audio_passthrough::BitstreamOutput>,
}

const STREAM_PROBE_TIMEOUT: Duration = Duration::from_secs(10);

struct Pending {
    core: Option<CorePlayer>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(core) = self.core.as_mut() {
            core.stop_and_join_threads();
        }
    }
}

#[derive(Default)]
struct RadioState {
    last_position_ms: i64,
    announced_paused: Option<bool>,
    tracks_sent: bool,
    ended: bool,
    failed: bool,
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
        let kind = lumina_video_core::audio_desc::pid_of_track_id(&t.id)
            .and_then(|pid| kinds.iter().find(|k| k.pid == pid))
            .map(|k| k.kind);
        track.description = lumina_video_core::audio_desc::is_audio_description(
            t.language.as_deref(),
            t.title.as_deref(),
            kind,
        );
        track.selected = info.selected_audio == Some(t.index);
        track.unavailable = t.unavailable.clone();
        track.sample_rate = t.sample_rate;
        track.bitrate = t.bitrate;
        track.atmos = t.object_audio;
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
        lumina_video_core::decode_open::set_semi_planar_software(true);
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
            radio: None,
            radio_state: RadioState::default(),
            last_arrival: None,
            tap: None,
            pending: None,
            pin: lumina_video_core::decode_open::Pin::Any,
            url: None,
            clock: None,
            offset_trace: None,
            cadence_rate: None,
            layer: None,
            layer_route: false,
            audio_target: None,
            session: None,
            preference: Default::default(),
            aspect: Aspect::Fit,
            rect: None,
            open_error: None,
            bitstream: None,
        }
    }

    pub fn with_bitstream(
        mut self,
        bitstream: Option<lumina_video_core::audio_passthrough::BitstreamOutput>,
    ) -> LuminaPlayer {
        self.bitstream = bitstream;
        self
    }

    pub fn with_presented_layer(mut self, layer: Option<PresentedLayer>) -> LuminaPlayer {
        self.layer_route = layer.as_ref().is_some_and(|l| {
            l.offer().state == lumina_video_core::playback_plan::OptionState::Chosen
        });
        self.layer = layer;
        self
    }

    pub fn presented_layer(&self) -> Option<PresentedLayer> {
        self.layer.clone()
    }

    fn builder(&self, url: &str, start_secs: u32) -> PlayerBuilder {
        let mut builder = PlayerBuilder::new(url)
            .start_at(start_secs)
            .pin_decoder(self.pin.clone())
            .attach_audio_after_open()
            .deliver_frames()
            .audio_preference(self.preference)
            .aspect(self.aspect)
            .audio_history(crate::config::audio_buffer_history_file(
                &crate::config::config_dir(),
            ));
        if let Some(output) = self.bitstream.clone() {
            builder = builder.bitstream_output(output);
        }
        if let Some(layer) = self.layer.clone() {
            builder = builder.with_presented_layer(layer);
        }
        if let Some(rect) = self.rect {
            builder = builder.video_rect(rect);
        }
        builder
    }

    pub fn stats(&self) -> PullStats {
        self.stats
    }

    fn open(&mut self, url: &str, start_secs: u32) {
        let config = self.builder(url, start_secs).negotiate();
        let url = config.url().to_string();
        self.url = Some(url.clone());
        if config.route() == PlayerRoute::Presented {
            match config.open() {
                Ok(BuiltPlayer::Presented(session)) => self.session = Some(session),
                Ok(BuiltPlayer::Frames(_)) => {
                    self.open_error = Some("the layer route opened a frame player".into())
                }
                Err(e) => self.open_error = Some(e),
            }
            return;
        }
        self.probe_colour(&url);
        match config.open() {
            Ok(BuiltPlayer::Frames(core)) => self.pending = Some(Pending { core: Some(*core) }),
            Ok(BuiltPlayer::Presented(_)) => {
                self.open_error = Some("the frame route opened a layer player".into());
                return;
            }
            Err(e) => {
                self.open_error = Some(e);
                return;
            }
        }
        self.clock = None;
        self.offset_trace = Some(lumina_video_core::metrics::av_offset::AvOffsetTrace::default());
        self.tap = lumina_video_core::metrics::stream_tap::is_live_satip(&url)
            .then(|| lumina_video_core::metrics::stream_tap::StreamTap::start(&url))
            .flatten();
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
        let ready = self
            .pending
            .as_mut()?
            .core
            .as_mut()
            .is_some_and(|c| c.check_init_complete());
        if !ready {
            return None;
        }
        let mut core = self.pending.take()?.core.take()?;
        if let lumina_video_core::video::VideoState::Error(e) = core.state() {
            return Some(e.to_string());
        }
        self.opened_at = Some(Instant::now());
        let stream_colour = core
            .stream_colour()
            .and_then(|c| tv_colour_from_decoder(&c));
        if let Some(colour) = stream_colour {
            let mut s = self.shared.lock().unwrap();
            if s.colour.is_none() {
                s.tone = tone_params(&colour);
                s.colour = Some(colour);
            }
        }
        if !core.attach_audio() {
            log::info!("no audio for this stream");
        }
        let handle = core.audio_handle().clone();
        handle.set_volume(self.volume);
        handle.set_muted(self.muted);
        handle.set_user_delay_ms(self.audio_delay_ms);
        core.scheduler_mut().set_audio_handle(handle.clone());
        self.clock = Some(handle.clone());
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
        self.shared
            .lock()
            .unwrap()
            .texture
            .as_ref()
            .map(|t| t.format())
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
            self.shared
                .lock()
                .unwrap()
                .present
                .set_source_fps(Some(fps));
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
                    && let Some(line) = trace.note(
                        lumina_video_core::metrics::av_offset::offset_ms(frame.pts, audio),
                        Instant::now(),
                    )
                {
                    let core = self.core.as_ref();
                    let context = lumina_video_core::metrics::av_offset::PlaybackContext {
                        shown_fps: core.map_or(0.0, |c| c.sync_metrics_snapshot().current_fps),
                        source_fps: core.and_then(|c| c.frame_rate()),
                        underruns: clock.underruns(),
                        sink: clock.output_report().map(|o| o.device),
                        sink_latency_ms: clock.output_delay().as_secs_f64() * 1000.0,
                        user_delay_ms: clock.user_delay_ms(),
                        decoder: core
                            .and_then(|c| c.decode_path())
                            .map(|p| format!("{:?}", p.path)),
                    };
                    log::info!("{line}, {}", context.text());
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
                    if self.stats.frames.is_multiple_of(50) {
                        log::debug!(
                            "video frame {} imported {:?} {:?} zero copy {}",
                            self.stats.frames,
                            t.dimensions(),
                            t.format(),
                            t.is_zero_copy()
                        );
                    }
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
        let shared = Arc::downgrade(&self.shared);
        let url = url.to_string();
        std::thread::spawn(move || {
            let facts = lumina_video_core::stream_probe::probe(&url, STREAM_PROBE_TIMEOUT);
            if let Some(why) = &facts.unread {
                log::info!("stream facts not read here: {why}");
            }
            let Some(shared) = shared.upgrade() else {
                return;
            };
            let mut s = shared.lock().unwrap();
            if s.generation != generation {
                return;
            }
            s.deint.decoded = facts.interlace();
            if let Some(scan) = facts.scan.clone() {
                s.deint.stream = scan.interlace;
                s.facts = Some(scan);
            }
            s.pmt_audio = facts.pmt_audio.clone();
            if declared.is_some_and(|c| c.maps_with_rpu()) {
                let rpu = facts
                    .dolby_vision_rpu
                    .as_deref()
                    .and_then(|nal| DoviParams::from_nal(nal).ok());
                if let Some(rpu) = &rpu {
                    s.tone = Some(rpu.tone());
                }
                s.dovi = rpu;
                return;
            }
            if let Some(colour) = facts.colour.as_ref().and_then(tv_colour_from_decoder) {
                s.tone = tone_params(&colour);
                s.colour = Some(colour);
            }
        });
    }
}

impl LuminaPlayer {
    fn poll_radio(&mut self) -> Vec<PlayerEvent> {
        let mut out = Vec::new();
        let Some(r) = self.radio.as_ref() else {
            return out;
        };
        let st = &mut self.radio_state;
        let status = r.handle().status();
        let reading = r.reading();
        if let Some(e) = status
            .error
            .clone()
            .filter(|_| !st.failed && reading.frames == 0)
        {
            st.failed = true;
            out.push(PlayerEvent::Failed(format!("Audio error: {e}")));
            return out;
        }
        if status.ended && !st.ended {
            st.ended = true;
            out.push(PlayerEvent::Ended { finished: true });
        }
        if reading.frames == 0 {
            return out;
        }
        if !st.tracks_sent && status.codec.is_some() {
            st.tracks_sent = true;
            let mut t = Track::new(0, "audio");
            t.codec = status
                .codec
                .as_deref()
                .map(lumina_video_core::audio_only::codec_id);
            t.bitrate = status.bitrate;
            t.sample_rate = Some(status.source_rate).filter(|r| *r > 0);
            t.channels = Some(status.source_channels).filter(|c| *c > 0);
            t.selected = true;
            t.default = true;
            out.push(PlayerEvent::Tracks(vec![t]));
        }
        let bucket = r.position().as_millis() as i64 / 100;
        if bucket != st.last_position_ms {
            st.last_position_ms = bucket;
            out.push(PlayerEvent::Position(r.position().as_secs_f64()));
        }
        if st.announced_paused != Some(r.is_paused()) {
            st.announced_paused = Some(r.is_paused());
            out.push(PlayerEvent::Paused(r.is_paused()));
        }
        out
    }
}

impl Player for LuminaPlayer {
    fn set_refresh_hz(&mut self, hz: f32) {
        self.shared.lock().unwrap().present.set_refresh_hz(hz);
    }
    fn start_audio_only(&mut self, url: &str, _start_secs: u32) -> Result<(), String> {
        self.stop();
        self.radio = Some(lumina_video_core::audio_only::AudioOnly::open(
            url,
            self.volume,
            self.muted,
        )?);
        self.radio_state = RadioState {
            last_position_ms: -1,
            ..RadioState::default()
        };
        Ok(())
    }

    fn audio_reading(&self) -> Option<lumina_video_core::player_api::AudioReading> {
        if let Some(s) = self.session.as_ref() {
            return s.audio_reading();
        }
        self.radio.as_ref().map(|r| {
            let m = r.reading();
            lumina_video_core::player_api::AudioReading {
                frames: m.frames,
                rms: m.rms,
                peak: m.peak,
            }
        })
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
        if let Some(s) = self.session.as_mut() {
            return s.toggle_pause();
        }
        if let Some(r) = self.radio.as_mut() {
            r.toggle_pause();
            return;
        }
        if let Some(core) = self.core.as_mut() {
            if core.is_playback_requested() {
                core.pause();
            } else {
                core.play();
            }
        }
    }

    fn seek(&mut self, delta_secs: f64) {
        if let Some(s) = self.session.as_mut() {
            return s.seek(delta_secs);
        }
        let Some(core) = self.core.as_ref() else {
            return;
        };
        let target = (core.position().as_secs_f64() + delta_secs).max(0.0);
        self.seek_to(target);
    }

    fn seek_to(&mut self, secs: f64) {
        if let Some(s) = self.session.as_mut() {
            return s.seek_to(secs);
        }
        if let Some(core) = self.core.as_mut() {
            let mut target = secs.max(0.0);
            if let Some(d) = core.duration() {
                target = target.min((d.as_secs_f64() - 0.5).max(0.0));
            }
            core.seek(Duration::from_secs_f64(target));
            self.last_frame_pts = None;
        }
    }

    fn set_audio(&mut self, id: i64) {
        if let Some(s) = self.session.as_mut() {
            return s.set_audio(id);
        }
        if let Some(core) = self.core.as_mut() {
            core.select_audio_track(id as u32);
        }
    }

    fn set_subtitle(&mut self, id: Option<i64>) {
        if let Some(core) = self.core.as_mut() {
            core.select_subtitle_track(id.map(|i| i as u32));
            if id.is_some() && core.decode_path().is_some_and(|p| p.is_software()) {
                let at = self
                    .last_frame_pts
                    .map(Duration::from_secs_f64)
                    .unwrap_or_else(|| core.position());
                core.seek(at);
            }
        }
    }

    fn set_volume(&mut self, percent: u32) {
        self.volume = percent.min(100);
        if let Some(r) = self.radio.as_ref() {
            r.set_volume(self.volume);
        }
        if let Some(core) = self.core.as_mut() {
            core.set_volume(self.volume);
        }
    }

    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Some(r) = self.radio.as_ref() {
            r.set_muted(muted);
        }
        if let Some(core) = self.core.as_mut() {
            core.set_muted(muted);
        }
    }

    fn set_audio_target(&mut self, target: &tv_core::audio::settings::SinkTarget) {
        use lumina_video_core::output_choice::{OutputChoice, choose};
        use tv_core::audio::settings::SinkTarget;
        choose(&match target {
            SinkTarget::SystemDefault | SinkTarget::Unset => OutputChoice::Default,
            SinkTarget::Named(n) => OutputChoice::Named(n.clone()),
            SinkTarget::Alsa(d) => OutputChoice::Alsa(d.clone()),
        });
        let before = self.audio_target.replace(target.clone());
        if before.is_some_and(|b| b != *target)
            && let Some(s) = self.session.as_mut()
        {
            s.audio_output_changed();
        }
    }

    fn set_audio_output(&mut self, device: Option<&str>) {
        use lumina_video_core::output_choice::{OutputChoice, choose};
        choose(&match device {
            Some(pcm) => OutputChoice::Alsa(pcm.to_string()),
            None => OutputChoice::Default,
        });
    }

    fn set_audio_delay_ms(&mut self, ms: i32) {
        self.audio_delay_ms = ms;
        if let Some(clock) = self.clock.as_ref() {
            clock.set_user_delay_ms(ms);
        }
    }

    fn set_speed(&mut self, speed: f32) {
        if let Some(core) = self.core.as_mut() {
            core.set_speed(speed);
        }
    }

    fn set_aspect(&mut self, aspect: Aspect) {
        self.aspect = aspect;
        if let Some(s) = self.session.as_mut() {
            s.set_aspect(aspect);
        }
        self.shared.lock().unwrap().aspect = to_mode(aspect);
    }

    fn set_video_rect(&mut self, rect: VideoRect) {
        self.rect = Some(rect);
        if let Some(s) = self.session.as_mut() {
            s.set_video_rect(rect);
        }
    }

    fn video_size(&self) -> Option<(u32, u32)> {
        self.session.as_ref().and_then(|s| s.video_size())
    }

    fn shows_on_platform_layer(&self) -> bool {
        self.layer_route
    }

    fn set_audio_preference(
        &mut self,
        preference: lumina_video_core::audio_policy::OutputPreference,
    ) {
        self.preference = preference;
        if let Some(s) = self.session.as_mut() {
            s.set_audio_preference(preference);
        }
        if let Some(core) = self.core.as_mut() {
            core.set_audio_preference(preference);
        }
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

    fn counters(&self) -> lumina_video_core::player_api::PlayerCounters {
        lumina_video_core::player_api::PlayerCounters {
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
        if let Some(s) = self.session.as_ref() {
            return s.reading();
        }
        let mut out = PipelineReading::default();
        if let Some(core) = self.core.as_ref() {
            out.decoded_size = core.dimensions();
            out.feed = Some(lumina_video_core::metrics::feed::FeedReading {
                position_secs: core.position().as_secs_f64(),
                ..Default::default()
            });
            let metrics = core.sync_metrics_snapshot();
            out.fps = Some(metrics.current_fps).filter(|f| *f > 0.0);
            out.late_frames = Some(metrics.steady_out_of_sync_count);
            out.dropped_frames = Some(self.dropped_frames);
            out.buffer_percent = Some(core.buffering_percent());
            {
                let tap = self.tap.as_ref().map(|t| t.reading());
                let output = self.clock.as_ref().and_then(|c| c.output_report());
                let status = self.clock.as_ref().map(|c| c.status());
                let stall = self.clock.as_ref().and_then(|c| {
                    lumina_video_core::metrics::audio_probe::clock_stall(
                        c.samples_played(),
                        core.position(),
                        output.as_ref().map(|l| l.device.as_str()),
                        status.as_ref().and_then(|s| s.error.as_deref()),
                    )
                });
                let health = lumina_video_core::metrics::audio_probe::health(
                    Some(metrics.current_drift_us),
                    out.fps,
                    core.frame_rate(),
                    tap.as_ref(),
                    stall,
                    output.as_ref(),
                );
                lumina_video_core::metrics::audio_probe::trace(&health);
                out.audio_health = Some(health);
            }
        }
        {
            out.decoder = self.core.as_ref().and_then(|c| c.decoder_pick());
            out.audio_out = self.core.as_ref().and_then(|c| c.audio_out());
        }
        let s = self.shared.lock().unwrap();
        out.facts = s.facts.clone();
        out.shown = s.present.reading(self.stats.frames);
        out.scan = (s.facts.is_some() || s.deint.decoded.is_some()).then(|| s.deint.interlace());
        out.deinterlaced = s.deinterlaced_now().then(|| DeinterlaceReading {
            method: match s.deint.last_pass() {
                Some(lumina_video_core::deinterlace::policy::Pass::Bob) => "bob",
                _ => "motion adaptive",
            },
            cost_ms: s.deint.adaptive_cost_ms(),
            frame_fps: s.deint.frame_rate().unwrap_or(0.0),
        });
        if s.deinterlaced_now() {
            out.fps = lumina_video_core::deinterlace::policy::presented_rate(
                s.deint.field_rate(),
                s.deint.frame_rate(),
            );
        }
        out
    }

    fn opened_at(&self) -> Option<Instant> {
        self.opened_at
    }

    fn stream_marks(&self) -> Option<lumina_video_core::metrics::zap_stages::StreamMarks> {
        self.tap.as_ref().map(|t| t.marks())
    }

    fn set_deinterlace(&mut self, settings: lumina_video_core::deinterlace::policy::Settings) {
        self.shared.lock().unwrap().deint.set_settings(settings);
    }

    fn decode_options(
        &self,
        need: &lumina_video_core::decode_attempts::StreamNeed,
    ) -> lumina_video_core::decode_attempts::DecodeOptions {
        lumina_video_core::decode_open::options_for(need)
    }

    fn pin_decoder(
        &mut self,
        candidate: Option<&lumina_video_core::decode_attempts::DecodeCandidate>,
    ) -> Result<(), String> {
        self.pin = lumina_video_core::decode_open::pin_of(candidate)?;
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

    fn bitstream_refusal(&self) -> Option<String> {
        self.clock
            .as_ref()
            .and_then(|c| c.status().bitstream_refusal)
    }

    fn stop(&mut self) {
        if let Some(mut s) = self.session.take() {
            s.stop();
        }
        self.open_error = None;
        self.deferred = None;
        self.pending = None;
        {
            if let Some(r) = self.radio.take() {
                self.gate.close(r);
            }
        }
        if let Some(core) = self.core.take() {
            self.gate.close(core);
        }
        {
            self.tap = None;
        }
        self.shared.lock().unwrap().drop_picture();
    }

    fn poll(&mut self) -> Vec<PlayerEvent> {
        self.open_when_clear();
        if let Some(e) = self.open_error.take() {
            return vec![PlayerEvent::Failed(e)];
        }
        if let Some(s) = self.session.as_mut() {
            return s.poll();
        }
        if self.radio.is_some() {
            return self.poll_radio();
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
            if let Some(core) = self.core.take() {
                self.gate.close(core);
            }
            self.shared.lock().unwrap().drop_picture();
            out.push(PlayerEvent::Failed(format!(
                "The graphics driver rejected the picture: {why}"
            )));
            return out;
        }
        if let VideoState::Error(e) = core.state() {
            let msg = e.to_string();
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
            }
            core.play();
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
            if previous
                .as_ref()
                .map(|p| to_tracks(p, &previous_kinds))
                .as_ref()
                != Some(&tracks)
            {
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
            if let Some(core) = self.core.take() {
                self.gate.close(core);
            }
            self.shared.lock().unwrap().drop_picture();
        }
        out
    }

    fn is_running(&self) -> bool {
        if let Some(s) = self.session.as_ref() {
            return s.is_running();
        }
        if self.radio.is_some() || self.open_error.is_some() {
            return true;
        }
        self.core.is_some() || self.deferred.is_some() || self.pending.is_some()
    }
}
