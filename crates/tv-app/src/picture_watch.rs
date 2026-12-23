use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use glass_bench_core::geom::Rect;
use glass_bench_render::{Gpu, Painter, Renderer, SCENE_FORMAT};

use crate::lumina_player::LuminaLayer;
use crate::surface_plan::SurfacePlan;

const GRID: (u32, u32) = (16, 10);
const POINTS: u64 = (GRID.0 * GRID.1) as u64;
const SOURCE_ROW: u64 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64;
const SOURCE_BYTES: u64 = SOURCE_ROW * GRID.1 as u64;
const TEXEL: u64 = 4;
const EIGHT_BIT_STEP: f32 = 1.0 / 255.0;
const LIT_SOURCE_CODE: f32 = 0.25;
pub const BLACK_FOR: Duration = Duration::from_secs(1);
const PROBE_EVERY: Duration = Duration::from_millis(BLACK_FOR.as_millis() as u64 / 4);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub mean: f32,
    pub peak: f32,
}

impl Light {
    fn of(codes: impl Iterator<Item = [f32; 3]>) -> Light {
        let (mut sum, mut peak, mut count) = (0.0, 0.0f32, 0u32);
        for [r, g, b] in codes {
            sum += 0.2627 * r + 0.678 * g + 0.0593 * b;
            peak = peak.max(r).max(g).max(b);
            count += 1;
        }
        Light {
            mean: sum / count.max(1) as f32,
            peak,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureReading {
    pub presented: Light,
    pub source: Light,
}

impl PictureReading {
    pub fn lost_picture(&self) -> bool {
        self.presented.peak <= EIGHT_BIT_STEP && self.source.peak >= LIT_SOURCE_CODE
    }
}

fn code_of(format: wgpu::TextureFormat, bytes: [u8; 4]) -> Option<[f32; 3]> {
    let [a, g, c, _] = bytes.map(|b| b as f32 / 255.0);
    match format {
        wgpu::TextureFormat::Rgba8Unorm => Some([a, g, c]),
        wgpu::TextureFormat::Bgra8Unorm => Some([c, g, a]),
        wgpu::TextureFormat::Rgb10a2Unorm => {
            let v = u32::from_le_bytes(bytes);
            Some([0, 10, 20].map(|shift| ((v >> shift) & 0x3ff) as f32 / 1023.0))
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Tally {
    pub samples: u32,
    pub black: u32,
    presented: f32,
    source: f32,
}

impl Tally {
    pub fn add(&mut self, reading: PictureReading) {
        self.samples += 1;
        self.black += u32::from(reading.lost_picture());
        self.presented += reading.presented.mean;
        self.source += reading.source.mean;
    }

    fn mean(&self, sum: f32) -> Option<f64> {
        (self.samples > 0)
            .then(|| (f64::from(sum) / f64::from(self.samples) * 2550.0).round() / 10.0)
    }

    pub fn presented_mean(&self) -> Option<f64> {
        self.mean(self.presented)
    }

    pub fn source_mean(&self) -> Option<f64> {
        self.mean(self.source)
    }
}

fn why_unreadable(texture: &wgpu::Texture) -> Option<String> {
    if code_of(texture.format(), [0; 4]).is_none() {
        return Some(format!("{:?} is not a format it reads", texture.format()));
    }
    (!texture.usage().contains(wgpu::TextureUsages::COPY_SRC))
        .then(|| "the surface does not offer copies".to_string())
}

pub struct PictureProbe {
    gpu: Arc<Gpu>,
    source: wgpu::Texture,
    buffer: wgpu::Buffer,
    pending: Option<(wgpu::TextureFormat, Arc<AtomicBool>)>,
}

impl PictureProbe {
    pub fn new(gpu: Arc<Gpu>) -> PictureProbe {
        let source = gpu.device.create_texture(&offscreen_descriptor(
            "picture probe source",
            GRID,
            SCENE_FORMAT,
        ));
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture probe"),
            size: SOURCE_BYTES + POINTS * TEXEL,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        PictureProbe {
            gpu,
            source,
            buffer,
            pending: None,
        }
    }

    pub fn start(
        &mut self,
        presented: &wgpu::Texture,
        picture: Rect,
        layer: &LuminaLayer,
    ) -> Result<(), String> {
        if let Some(why) = why_unreadable(presented) {
            return Err(why);
        }
        if self.pending.is_some() {
            return Ok(());
        }
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        {
            let view = self.source.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("picture probe source"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            layer.draw_source(&mut pass, GRID.0 as f32, GRID.1 as f32);
        }
        encoder.copy_texture_to_buffer(
            self.source.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SOURCE_ROW as u32),
                    rows_per_image: None,
                },
            },
            self.source.size(),
        );
        for (i, origin) in grid_points(picture, (presented.width(), presented.height()))
            .into_iter()
            .enumerate()
        {
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    origin,
                    ..presented.as_image_copy()
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &self.buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: SOURCE_BYTES + i as u64 * TEXEL,
                        bytes_per_row: None,
                        rows_per_image: None,
                    },
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.gpu.queue.submit([encoder.finish()]);
        let mapped = Arc::new(AtomicBool::new(false));
        let done = mapped.clone();
        self.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                done.store(r.is_ok(), Ordering::Release)
            });
        self.pending = Some((presented.format(), mapped));
        Ok(())
    }

    pub fn take(&mut self) -> Option<PictureReading> {
        self.pending.as_ref()?;
        self.gpu.device.poll(wgpu::PollType::Poll).ok()?;
        self.read()
    }

    pub fn wait(&mut self) -> Option<PictureReading> {
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .ok()?;
        self.read()
    }

    fn read(&mut self) -> Option<PictureReading> {
        let (format, _) = self
            .pending
            .take_if(|(_, mapped)| mapped.load(Ordering::Acquire))?;
        let reading = {
            let bytes = self.buffer.slice(..).get_mapped_range().ok()?;
            let texel = |at: u64| std::array::from_fn(|i| bytes[at as usize + i]);
            let source = (0..GRID.1 as u64)
                .flat_map(|y| (0..GRID.0 as u64).map(move |x| y * SOURCE_ROW + x * TEXEL))
                .filter_map(|at| code_of(SCENE_FORMAT, texel(at)));
            let presented =
                (0..POINTS).filter_map(|i| code_of(format, texel(SOURCE_BYTES + i * TEXEL)));
            PictureReading {
                presented: Light::of(presented),
                source: Light::of(source),
            }
        };
        self.buffer.unmap();
        Some(reading)
    }
}

fn grid_points(picture: Rect, size: (u32, u32)) -> Vec<wgpu::Origin3d> {
    let at = |start: f32, length: f32, i: u32, n: u32, limit: u32| {
        let v = start + length * (i as f32 + 0.5) / n as f32;
        (v.max(0.0) as u32).min(limit.saturating_sub(1))
    };
    (0..GRID.1)
        .flat_map(|y| (0..GRID.0).map(move |x| (x, y)))
        .map(|(x, y)| wgpu::Origin3d {
            x: at(picture.x, picture.w, x, GRID.0, size.0),
            y: at(picture.y, picture.h, y, GRID.1, size.1),
            z: 0,
        })
        .collect()
}

fn offscreen_descriptor(
    label: &'static str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    }
}

pub struct OffscreenWindow {
    renderer: Renderer,
    probe: PictureProbe,
    layer: LuminaLayer,
    size: (u32, u32),
}

impl OffscreenWindow {
    pub fn new(
        gpu: Arc<Gpu>,
        layer: LuminaLayer,
        size: (u32, u32),
    ) -> Result<OffscreenWindow, String> {
        let mut renderer = Renderer::new(gpu.clone()).map_err(|e| format!("{e:#}"))?;
        renderer.set_video(Some(Arc::new(layer.clone())));
        Ok(OffscreenWindow {
            renderer,
            probe: PictureProbe::new(gpu),
            layer,
            size,
        })
    }

    pub fn picture(
        &mut self,
        plan: SurfacePlan,
        display_peak_nits: f32,
    ) -> Result<PictureReading, String> {
        let target = self
            .renderer
            .gpu
            .device
            .create_texture(&offscreen_descriptor(
                "offscreen window",
                self.size,
                plan.format,
            ));
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        self.renderer
            .set_hdr_output(plan.is_pq().then_some(display_peak_nits));
        self.renderer
            .render_to(
                &Painter::new(w, h),
                Some((&target.create_view(&Default::default()), plan.format)),
            )
            .map_err(|e| format!("{e:#}"))?;
        self.probe
            .start(&target, Rect::new(0.0, 0.0, w, h), &self.layer)?;
        self.probe
            .wait()
            .ok_or_else(|| "the picture could not be read back".to_string())
    }
}

#[derive(Default)]
pub struct BlackWatch {
    since: Option<Instant>,
    warned: bool,
    frames: u64,
}

impl BlackWatch {
    pub fn note(&mut self, reading: PictureReading, frames: u64, now: Instant) -> Option<String> {
        let moving = std::mem::replace(&mut self.frames, frames) != frames;
        if !moving {
            self.since = None;
            return None;
        }
        if !reading.lost_picture() {
            self.since = None;
            return std::mem::take(&mut self.warned).then(|| {
                format!(
                    "the presented picture is lit again (peak {:.0} of 255)",
                    reading.presented.peak * 255.0
                )
            });
        }
        let black = now.duration_since(*self.since.get_or_insert(now));
        if self.warned || black <= BLACK_FOR {
            return None;
        }
        self.warned = true;
        Some(format!(
            "the presented picture is black for {:.1} s while the decoded picture is lit (mean {:.0}, peak {:.0} of 255)",
            black.as_secs_f32(),
            reading.source.mean * 255.0,
            reading.source.peak * 255.0
        ))
    }
}

pub struct PictureWatch {
    probe: PictureProbe,
    black: BlackWatch,
    probed: Option<Instant>,
    frames: u64,
    refused: Option<String>,
}

impl PictureWatch {
    pub fn new(gpu: Arc<Gpu>) -> PictureWatch {
        PictureWatch {
            probe: PictureProbe::new(gpu),
            black: BlackWatch::default(),
            probed: None,
            frames: 0,
            refused: None,
        }
    }

    pub fn frame(
        &mut self,
        app: &crate::app::App,
        presented: &wgpu::Texture,
        space: wgpu::SurfaceColorSpace,
        now: Instant,
    ) {
        if let Some(reading) = self.probe.take()
            && let Some(line) = self.black.note(reading, self.frames, now)
        {
            log::warn!(
                "{line}, surface {:?} {space:?}, {:?}, tone {:?}",
                presented.format(),
                app.hdr_decision().0,
                app.video_layer().and_then(|l| l.tone())
            );
        }
        if self
            .probed
            .is_some_and(|at| now.duration_since(at) < PROBE_EVERY)
        {
            return;
        }
        let (Some(layer), Some(picture)) = (app.video_layer(), app.picture_rect()) else {
            return;
        };
        self.probed = Some(now);
        self.frames = app.playback.player.counters().frames_decoded;
        let refused = self.probe.start(presented, picture, layer).err();
        if refused.is_some() && refused != self.refused {
            log::info!(
                "black picture watch off: {}",
                refused.as_deref().unwrap_or_default()
            );
        }
        self.refused = refused;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(v: f32) -> Light {
        Light { mean: v, peak: v }
    }

    fn reading(presented: f32, source: f32) -> PictureReading {
        PictureReading {
            presented: light(presented),
            source: light(source),
        }
    }

    fn lines(steps: &[(PictureReading, u64)]) -> Vec<Option<String>> {
        let start = Instant::now();
        let mut watch = BlackWatch::default();
        steps
            .iter()
            .enumerate()
            .map(|(i, (r, frames))| watch.note(*r, *frames, start + PROBE_EVERY * i as u32))
            .collect()
    }

    #[test]
    fn a_lit_source_shown_black_for_over_a_second_warns_once_and_then_reports_recovery() {
        let mut steps: Vec<_> = (1..=12).map(|i| (reading(0.0, 0.5), i * 6)).collect();
        steps.push((reading(0.4, 0.5), 100));
        let got = lines(&steps);
        let said: Vec<usize> = (0..got.len()).filter(|i| got[*i].is_some()).collect();
        assert_eq!(said, [5, 12], "{got:?}");
        assert!(got[5].as_ref().unwrap().contains("black for 1.2 s"));
        assert!(got[12].as_ref().unwrap().contains("lit again"));
    }

    #[test]
    fn a_dark_scene_a_paused_film_and_a_lit_picture_stay_quiet() {
        let dark: Vec<_> = (1..=12).map(|i| (reading(0.0, 0.05), i)).collect();
        let paused: Vec<_> = (1..=12).map(|_| (reading(0.0, 0.5), 7)).collect();
        let lit: Vec<_> = (1..=12).map(|i| (reading(0.2, 0.5), i)).collect();
        for steps in [dark, paused, lit] {
            assert!(lines(&steps).iter().all(Option::is_none));
        }
    }

    #[test]
    fn every_format_the_window_picks_is_read_in_its_own_channel_order() {
        for format in crate::surface_plan::WINDOW_FORMATS {
            let red = match format {
                wgpu::TextureFormat::Bgra8Unorm => [0, 0, 255, 255],
                wgpu::TextureFormat::Rgb10a2Unorm => 0x3ffu32.to_le_bytes(),
                _ => [255, 0, 0, 255],
            };
            assert_eq!(code_of(format, red), Some([1.0, 0.0, 0.0]), "{format:?}");
        }
    }

    #[test]
    fn grid_points_stay_inside_the_picture_and_the_surface() {
        for p in grid_points(Rect::new(0.0, 300.0, 390.0, 220.0), (390, 844)) {
            assert!(p.x < 390 && (300..520).contains(&p.y), "{p:?}");
        }
        for p in grid_points(Rect::new(-50.0, -50.0, 900.0, 900.0), (64, 36)) {
            assert!(p.x < 64 && p.y < 36, "{p:?}");
        }
    }
}
