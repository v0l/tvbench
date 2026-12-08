use std::collections::HashMap;

use anyhow::{Context, Result};
use glyphon::{Cache, ColorMode, SwashCache, TextAtlas, TextRenderer, Viewport};
use wgpu::util::DeviceExt;

use crate::scene::{Instance, Item, Painter, TextItem, TextureId};
use crate::text::TextEngine;

pub const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub trait VideoLayer {
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, width: f32, height: f32);
    fn draw_hdr(
        &self,
        _pass: &mut wgpu::RenderPass<'_>,
        _width: f32,
        _height: f32,
        _display_peak_nits: f32,
    ) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QualityProfile {
    pub blur: bool,
    pub blur_divisor: u32,
    pub blur_passes: u32,
    pub shadow: bool,
    pub glow: bool,
    pub msaa_samples: u32,
    pub anisotropy: u16,
    pub mips: bool,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::High, Quality::Medium, Quality::Low];

    pub fn profile(self) -> QualityProfile {
        let high = QualityProfile {
            blur: true,
            blur_divisor: 4,
            blur_passes: 2,
            shadow: true,
            glow: true,
            msaa_samples: 1,
            anisotropy: 4,
            mips: true,
        };
        match self {
            Quality::High => high,
            Quality::Medium => QualityProfile {
                blur_divisor: 8,
                blur_passes: 1,
                ..high
            },
            Quality::Low => QualityProfile {
                blur_divisor: 16,
                blur_passes: 1,
                ..high
            },
        }
    }

    pub fn from_env_var(name: &str) -> Option<Quality> {
        match std::env::var(name).ok()?.to_lowercase().as_str() {
            "low" => Some(Quality::Low),
            "medium" => Some(Quality::Medium),
            "high" => Some(Quality::High),
            _ => None,
        }
    }

    pub fn blur_divisor(self) -> u32 {
        self.profile().blur_divisor
    }

    pub fn blur_passes(self) -> u32 {
        self.profile().blur_passes
    }

    pub fn step_down(self) -> Option<Quality> {
        match self {
            Quality::High => Some(Quality::Medium),
            Quality::Medium => Some(Quality::Low),
            Quality::Low => None,
        }
    }

    pub fn msaa_samples(self) -> u32 {
        self.profile().msaa_samples
    }

    pub fn step_up(self) -> Option<Quality> {
        match self {
            Quality::Low => Some(Quality::Medium),
            Quality::Medium => Some(Quality::High),
            Quality::High => None,
        }
    }
}

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    pub fn headless() -> Result<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        Self::with_instance(instance, None)
    }

    pub fn with_instance(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Gpu> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        }))
        .context("no adapter")?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("glass_bench"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .context("no device")?;
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
        })
    }

    pub fn adapter_name(&self) -> String {
        self.adapter.get_info().name
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    pub cpu_ms: f32,
    pub gpu_wait_ms: f32,
    pub quads: usize,
    pub texts: usize,
    pub draws: usize,
    pub blur_passes: usize,
}

struct Tex {
    bind: wgpu::BindGroup,
    size: (u32, u32),
    bytes: usize,
}

struct Target {
    view: wgpu::TextureView,
    texture: wgpu::Texture,
    size: (u32, u32),
}

struct MsaaTarget {
    view: wgpu::TextureView,
    size: (u32, u32),
    samples: u32,
}

struct Glass {
    full_half: wgpu::TextureView,
    quarter: wgpu::TextureView,
    eighth_a: wgpu::TextureView,
    eighth_b: wgpu::TextureView,
    result_bind: wgpu::BindGroup,
    sizes: [(u32, u32); 3],
    divisor: u32,
    full: (u32, u32),
}

enum Batch {
    Quads {
        tex: TextureId,
        range: std::ops::Range<u32>,
    },
    Text(Vec<TextItem>),
    Snapshot,
}

pub struct Renderer {
    pub gpu: std::sync::Arc<Gpu>,
    pub text: TextEngine,
    pub quality: Quality,
    pub mipmaps: bool,
    pub msaa_override: Option<u32>,
    swash: SwashCache,
    atlas: TextAtlas,
    viewport: Viewport,
    text_renderers: Vec<TextRenderer>,
    ui_pipelines: HashMap<u32, wgpu::RenderPipeline>,
    ui_shader: wgpu::ShaderModule,
    ui_layout: wgpu::PipelineLayout,
    text_samples: u32,
    msaa_target: Option<MsaaTarget>,
    tex_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    globals_buf: wgpu::Buffer,
    globals_bind: wgpu::BindGroup,
    instance_buf: wgpu::Buffer,
    instance_cap: usize,
    textures: HashMap<TextureId, Tex>,
    next_tex: u32,
    target: Option<Target>,
    glass: Option<Glass>,
    blur_layout: wgpu::BindGroupLayout,
    blur_pipeline: wgpu::RenderPipeline,
    blit_pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    blit_shader: wgpu::ShaderModule,
    blur_pipeline_layout: wgpu::PipelineLayout,
    pub stats: FrameStats,
    video: Option<std::sync::Arc<dyn VideoLayer + Send + Sync>>,
    hdr_peak: Option<f32>,
    hdr_video: Option<Target>,
    hdr_composer: Option<crate::tonemap::HdrComposer>,
}

fn instance_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
        0 => Float32x4,
        1 => Float32x4,
        2 => Float32x4,
        3 => Float32x4,
        4 => Float32x4,
        5 => Float32x2,
        6 => Float32x4,
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Instance>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &ATTRS,
    }
}

const PREMUL_OVER: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

fn make_ui_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    samples: u32,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ui"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(instance_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: SCENE_FORMAT,
                blend: Some(PREMUL_OVER),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: samples,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

impl Renderer {
    #[cfg(feature = "bundled-fonts")]
    pub fn new(gpu: std::sync::Arc<Gpu>) -> Result<Renderer> {
        Self::with_fonts(gpu, &crate::text::FontSet::bundled())
    }

    pub fn with_fonts(
        gpu: std::sync::Arc<Gpu>,
        fonts: &crate::text::FontSet,
    ) -> Result<Renderer> {
        let device = &gpu.device;
        let queue = &gpu.queue;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ui.wgsl").into()),
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tex"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui"),
            bind_group_layouts: &[Some(&globals_layout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let mut ui_pipelines = HashMap::new();
        ui_pipelines.insert(1, make_ui_pipeline(device, &shader, &layout, 1));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: Quality::High.profile().anisotropy,
            ..Default::default()
        });
        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buf.as_entire_binding(),
            }],
        });
        let instance_cap = 4096;
        let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: (instance_cap * std::mem::size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let blur_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blur"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/blur.wgsl").into()),
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blur"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blur_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blur"),
            bind_group_layouts: &[Some(&blur_layout)],
            immediate_size: 0,
        });
        let make_blur = |format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("blur"),
                layout: Some(&blur_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &blur_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &blur_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let blur_pipeline = make_blur(SCENE_FORMAT);
        let mut blit_pipelines = HashMap::new();
        blit_pipelines.insert(SCENE_FORMAT, make_blur(SCENE_FORMAT));

        let cache = Cache::new(device);
        let viewport = Viewport::new(device, &cache);
        let atlas = TextAtlas::with_color_mode(device, queue, &cache, SCENE_FORMAT, ColorMode::Web);

        let mut r = Renderer {
            gpu: gpu.clone(),
            text: TextEngine::with_fonts(false, fonts),
            quality: Quality::High,
            mipmaps: true,
            msaa_override: None,
            swash: SwashCache::new(),
            atlas,
            viewport,
            text_renderers: Vec::new(),
            ui_pipelines,
            ui_shader: shader,
            ui_layout: layout,
            text_samples: 1,
            msaa_target: None,
            tex_layout,
            sampler,
            globals_buf,
            globals_bind,
            instance_buf,
            instance_cap,
            textures: HashMap::new(),
            next_tex: 1,
            target: None,
            glass: None,
            blur_layout,
            blur_pipeline,
            blit_pipelines,
            blit_shader: blur_shader,
            blur_pipeline_layout,
            stats: FrameStats::default(),
            video: None,
            hdr_peak: None,
            hdr_video: None,
            hdr_composer: None,
        };
        let white = r.upload_with_id(TextureId::WHITE, 1, 1, &[255, 255, 255, 255]);
        let _ = white;
        Ok(r)
    }

    fn make_tex_bind(&self, view: &wgpu::TextureView) -> wgpu::BindGroup {
        self.gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tex"),
                layout: &self.tex_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            })
    }

    fn upload_with_id(&mut self, id: TextureId, w: u32, h: u32, rgba: &[u8]) -> TextureId {
        let mips = if self.mipmaps && self.quality.profile().mips && w > 1 && h > 1 {
            crate::mips::mip_count(w, h)
        } else {
            1
        };
        let chain;
        let data: &[u8] = if mips > 1 {
            chain = crate::mips::mip_chain(w, h, rgba);
            &chain
        } else {
            rgba
        };
        let texture = self.gpu.device.create_texture_with_data(
            &self.gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("image"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: mips,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            data,
        );
        let view = texture.create_view(&Default::default());
        let bind = self.make_tex_bind(&view);
        self.textures.insert(
            id,
            Tex {
                bind,
                size: (w, h),
                bytes: data.len(),
            },
        );
        id
    }

    pub fn create_texture(&mut self, w: u32, h: u32, rgba: &[u8]) -> TextureId {
        let id = TextureId(self.next_tex);
        self.next_tex += 1;
        self.upload_with_id(id, w, h, rgba)
    }

    pub fn texture_size(&self, id: TextureId) -> Option<(u32, u32)> {
        self.textures.get(&id).map(|t| t.size)
    }

    pub fn remove_texture(&mut self, id: TextureId) {
        if id != TextureId::WHITE {
            self.textures.remove(&id);
        }
    }

    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    pub fn texture_bytes(&self) -> usize {
        self.textures.values().map(|t| t.bytes).sum()
    }

    pub fn measured_text_boxes(
        &mut self,
        p: &crate::scene::Painter,
    ) -> Vec<(String, f32, f32, f32, f32)> {
        let mut out = Vec::new();
        for item in &p.items {
            let crate::scene::Item::Text(t) = item else {
                continue;
            };
            if t.style.color.a <= 0.05
                || t.y + t.style.size * t.scale <= t.clip.y
                || t.y >= t.clip.y + t.clip.h
            {
                continue;
            }
            let m = self.text.measure(&t.text, &t.style);
            let slack = (t.style.max_width.unwrap_or(m.width) - m.width).max(0.0);
            let dx = match t.style.align {
                crate::scene::TextAlign::Left => 0.0,
                crate::scene::TextAlign::Center => slack * 0.5,
                crate::scene::TextAlign::Right => slack,
            };
            out.push((
                t.text.clone(),
                t.x + dx * t.scale,
                t.y,
                m.width * t.scale,
                m.height * t.scale,
            ));
        }
        out
    }

    pub fn truncated_texts(&mut self, p: &crate::scene::Painter) -> Vec<String> {
        let mut out = Vec::new();
        for item in &p.items {
            let crate::scene::Item::Text(t) = item else {
                continue;
            };
            if t.style.color.a <= 0.05 {
                continue;
            }
            if self.text.measure(&t.text, &t.style).truncated {
                out.push(t.text.clone());
            }
        }
        out
    }

    pub fn measure_text(
        &mut self,
        text: &str,
        style: &crate::scene::TextStyle,
    ) -> crate::text::TextMetrics {
        self.text.measure(text, style)
    }

    pub fn set_video(&mut self, layer: Option<std::sync::Arc<dyn VideoLayer + Send + Sync>>) {
        self.video = layer;
    }

    pub fn set_hdr_output(&mut self, display_peak_nits: Option<f32>) {
        self.hdr_peak = display_peak_nits;
    }

    pub fn hdr_output(&self) -> Option<f32> {
        self.hdr_peak
    }

    fn ensure_hdr_video(&mut self, w: u32, h: u32) {
        if self.hdr_video.as_ref().is_some_and(|t| t.size == (w, h)) {
            return;
        }
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hdr_video"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::tonemap::HDR_VIDEO_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        self.hdr_video = Some(Target {
            view,
            texture,
            size: (w, h),
        });
    }

    fn ensure_target(&mut self, w: u32, h: u32) {
        if self.target.as_ref().is_some_and(|t| t.size == (w, h)) {
            return;
        }
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        self.target = Some(Target {
            view,
            texture,
            size: (w, h),
        });
        self.glass = None;
    }

    fn ensure_msaa(&mut self, w: u32, h: u32, samples: u32) {
        if samples > 1 && !self.ui_pipelines.contains_key(&samples) {
            let p = make_ui_pipeline(&self.gpu.device, &self.ui_shader, &self.ui_layout, samples);
            self.ui_pipelines.insert(samples, p);
        }
        if samples != self.text_samples {
            self.text_renderers.clear();
            self.text_samples = samples;
        }
        if samples <= 1 {
            self.msaa_target = None;
            return;
        }
        if self
            .msaa_target
            .as_ref()
            .is_some_and(|m| m.size == (w, h) && m.samples == samples)
        {
            return;
        }
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene msaa"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        self.msaa_target = Some(MsaaTarget {
            view: texture.create_view(&Default::default()),
            size: (w, h),
            samples,
        });
    }

    fn make_rt(&self, w: u32, h: u32) -> (wgpu::Texture, wgpu::TextureView) {
        let t = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass"),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let v = t.create_view(&Default::default());
        (t, v)
    }

    fn ensure_glass(&mut self, full: (u32, u32)) {
        let div = self.quality.blur_divisor();
        if self
            .glass
            .as_ref()
            .is_some_and(|g| g.divisor == div && g.full == full)
        {
            return;
        }
        let half = ((full.0 / 2).max(1), (full.1 / 2).max(1));
        let quarter = ((full.0 / 4).max(1), (full.1 / 4).max(1));
        let eighth = ((full.0 / div).max(1), (full.1 / div).max(1));
        let (_, full_half) = self.make_rt(half.0, half.1);
        let (_, q) = self.make_rt(quarter.0, quarter.1);
        let (_, a) = self.make_rt(eighth.0, eighth.1);
        let (_, b) = self.make_rt(eighth.0, eighth.1);
        let result_bind = self.make_tex_bind(&b);
        self.glass = Some(Glass {
            full_half,
            quarter: q,
            eighth_a: a,
            eighth_b: b,
            result_bind,
            sizes: [half, quarter, eighth],
            divisor: div,
            full,
        });
    }

    fn blur_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        src: &wgpu::TextureView,
        dst: &wgpu::TextureView,
        params: [f32; 4],
    ) {
        let buf = self
            .gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("blur params"),
                contents: bytemuck::cast_slice(&params),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bind = self
            .gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blur"),
                layout: &self.blur_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(src),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("blur"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: dst,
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
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }

    fn run_blur(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let (w, h) = self.target.as_ref().unwrap().size;
        self.ensure_glass((w, h));
        let passes = self.quality.blur_passes();
        let pipe = &self.blur_pipeline;
        let g = self.glass.as_ref().unwrap();
        let scene = &self.target.as_ref().unwrap().view;
        let [half, quarter, eighth] = g.sizes;
        let px = |s: (u32, u32), k: f32| [k / s.0 as f32, k / s.1 as f32, 0.0, 0.0];
        let this: &Renderer = self;
        this.blur_pass(encoder, pipe, scene, &g.full_half, px((w, h), 1.0));
        this.blur_pass(encoder, pipe, &g.full_half, &g.quarter, px(half, 1.0));
        this.blur_pass(encoder, pipe, &g.quarter, &g.eighth_a, px(quarter, 1.0));
        for _ in 0..passes {
            let mut hp = px(eighth, 1.0);
            hp[1] = 0.0;
            hp[2] = 1.0;
            this.blur_pass(encoder, pipe, &g.eighth_a, &g.eighth_b, hp);
            let mut vp = px(eighth, 1.0);
            vp[0] = 0.0;
            vp[2] = 1.0;
            this.blur_pass(encoder, pipe, &g.eighth_b, &g.eighth_a, vp);
        }
        this.blur_pass(
            encoder,
            pipe,
            &g.eighth_a,
            &g.eighth_b,
            [0.0, 0.0, 2.0, 0.0],
        );
        self.stats.blur_passes += 3 + passes as usize * 2 + 1;
    }

    fn build_batches(&mut self, items: &[Item], instances: &mut Vec<Instance>) -> Vec<Batch> {
        let mut batches: Vec<Batch> = Vec::new();
        for it in items {
            match it {
                Item::Quad(inst, tex) => {
                    let idx = instances.len() as u32;
                    instances.push(*inst);
                    match batches.last_mut() {
                        Some(Batch::Quads { tex: t, range }) if *t == *tex => range.end = idx + 1,
                        _ => batches.push(Batch::Quads {
                            tex: *tex,
                            range: idx..idx + 1,
                        }),
                    }
                }
                Item::Text(t) => match batches.last_mut() {
                    Some(Batch::Text(v)) => v.push(t.clone()),
                    _ => batches.push(Batch::Text(vec![t.clone()])),
                },
                Item::Snapshot => batches.push(Batch::Snapshot),
            }
        }
        batches
    }

    pub fn render(&mut self, painter: &Painter) -> Result<()> {
        self.render_to(painter, None)
    }

    pub fn render_to(
        &mut self,
        painter: &Painter,
        present: Option<(&wgpu::TextureView, wgpu::TextureFormat)>,
    ) -> Result<()> {
        let started = std::time::Instant::now();
        let w = painter.width.round().max(1.0) as u32;
        let h = painter.height.round().max(1.0) as u32;
        self.ensure_target(w, h);
        let samples = if self.video.is_some() {
            1
        } else {
            self.msaa_override.unwrap_or(self.quality.msaa_samples())
        };
        let samples = if samples > 1
            && !self
                .gpu
                .adapter
                .get_texture_format_features(SCENE_FORMAT)
                .flags
                .sample_count_supported(samples)
        {
            1
        } else {
            samples
        };
        self.ensure_msaa(w, h, samples);
        self.text.begin_frame();
        self.stats = FrameStats::default();
        let queue = self.gpu.queue.clone();
        let device = self.gpu.device.clone();
        queue.write_buffer(
            &self.globals_buf,
            0,
            bytemuck::cast_slice(&[w as f32, h as f32, 1.0f32, 0.0f32]),
        );
        self.viewport.update(
            &queue,
            glyphon::Resolution {
                width: w,
                height: h,
            },
        );

        let mut instances: Vec<Instance> = Vec::with_capacity(painter.items.len());
        let batches = self.build_batches(&painter.items, &mut instances);
        self.stats.quads = instances.len();
        if instances.len() > self.instance_cap {
            self.instance_cap = instances.len().next_power_of_two();
            self.instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("instances"),
                size: (self.instance_cap * std::mem::size_of::<Instance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !instances.is_empty() {
            queue.write_buffer(&self.instance_buf, 0, bytemuck::cast_slice(&instances));
        }

        let text_batches = batches
            .iter()
            .filter(|b| matches!(b, Batch::Text(_)))
            .count();
        while self.text_renderers.len() < text_batches {
            self.text_renderers.push(TextRenderer::new(
                &mut self.atlas,
                &device,
                wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                None,
            ));
        }
        let mut ti = 0;
        for b in &batches {
            if let Batch::Text(items) = b {
                self.stats.texts += items.len();
                self.text
                    .prepare(
                        &mut self.text_renderers[ti],
                        &device,
                        &queue,
                        &mut self.atlas,
                        &self.viewport,
                        &mut self.swash,
                        items,
                    )
                    .map_err(|e| anyhow::anyhow!("text prepare: {e:?}"))?;
                ti += 1;
            }
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame"),
        });
        let hdr_path = self.hdr_peak.is_some()
            && self.video.is_some()
            && present.is_some_and(|(_, f)| f == crate::tonemap::HDR_OUTPUT_FORMAT);
        if hdr_path {
            self.ensure_hdr_video(w, h);
            if self.hdr_composer.is_none() {
                self.hdr_composer = Some(crate::tonemap::HdrComposer::new(
                    &self.gpu.device,
                    crate::tonemap::HDR_OUTPUT_FORMAT,
                ));
            }
        }
        let clear = if hdr_path {
            wgpu::Color::TRANSPARENT
        } else {
            wgpu::Color::BLACK
        };
        let mut first = true;
        if let Some(video) = self.video.clone() {
            let target = if hdr_path {
                self.hdr_video.as_ref().unwrap()
            } else {
                self.target.as_ref().unwrap()
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("video"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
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
            if hdr_path {
                video.draw_hdr(
                    &mut pass,
                    w as f32,
                    h as f32,
                    self.hdr_peak.unwrap_or(1000.0),
                );
            } else {
                video.draw(&mut pass, w as f32, h as f32);
                first = false;
            }
        }
        let mut text_i = 0;
        let mut open: Option<wgpu::RenderPass<'static>> = None;
        let mut draws = 0usize;

        let mut idx = 0;
        let order: Vec<usize> = (0..batches.len()).collect();
        while idx < order.len() {
            let b = &batches[idx];
            if let Batch::Snapshot = b {
                drop(open.take());
                self.run_blur(&mut encoder);
                idx += 1;
                continue;
            }
            if open.is_none() {
                let target = self.target.as_ref().unwrap();
                let load = if first {
                    wgpu::LoadOp::Clear(clear)
                } else {
                    wgpu::LoadOp::Load
                };
                first = false;
                let (view, resolve) = match (&self.msaa_target, samples > 1) {
                    (Some(m), true) => (&m.view, Some(&target.view)),
                    _ => (&target.view, None),
                };
                let pass = encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("scene"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view,
                            depth_slice: None,
                            resolve_target: resolve,
                            ops: wgpu::Operations {
                                load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    })
                    .forget_lifetime();
                open = Some(pass);
            }
            let pass = open.as_mut().unwrap();
            match b {
                Batch::Quads { tex, range } => {
                    pass.set_pipeline(&self.ui_pipelines[&samples]);
                    pass.set_bind_group(0, &self.globals_bind, &[]);
                    let bind = if *tex == TextureId::GLASS {
                        self.glass.as_ref().map(|g| &g.result_bind)
                    } else {
                        self.textures.get(tex).map(|t| &t.bind)
                    };
                    let bind = match bind {
                        Some(b) => b,
                        None => &self.textures[&TextureId::WHITE].bind,
                    };
                    pass.set_bind_group(1, bind, &[]);
                    pass.set_vertex_buffer(0, self.instance_buf.slice(..));
                    pass.draw(0..4, range.clone());
                    draws += 1;
                }
                Batch::Text(_) => {
                    self.text_renderers[text_i]
                        .render(&self.atlas, &self.viewport, pass)
                        .map_err(|e| anyhow::anyhow!("text render: {e:?}"))?;
                    text_i += 1;
                    draws += 1;
                }
                Batch::Snapshot => {}
            }
            idx += 1;
        }
        if first {
            let target = self.target.as_ref().unwrap();
            let _p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        drop(open.take());
        self.stats.draws = draws;

        if let Some((view, format)) = present {
            if hdr_path {
                let video = &self.hdr_video.as_ref().unwrap().view;
                let ui = &self.target.as_ref().unwrap().view;
                self.hdr_composer.as_ref().unwrap().compose(
                    &self.gpu.device,
                    &mut encoder,
                    video,
                    ui,
                    view,
                );
            } else {
                self.blit(&mut encoder, view, format);
            }
        }
        queue.submit(Some(encoder.finish()));
        self.atlas.trim();
        self.stats.cpu_ms = started.elapsed().as_secs_f32() * 1000.0;
        Ok(())
    }

    fn blit(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) {
        if !self.blit_pipelines.contains_key(&format) {
            let p = self
                .gpu
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("blit"),
                    layout: Some(&self.blur_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &self.blit_shader,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &self.blit_shader,
                        entry_point: Some("fs_main"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                });
            self.blit_pipelines.insert(format, p);
        }
        let pipe = &self.blit_pipelines[&format];
        let src = &self.target.as_ref().unwrap().view;
        self.blur_pass(encoder, pipe, src, view, [0.0, 0.0, 2.0, 0.0]);
    }

    pub fn wait_idle(&self) {
        let t = std::time::Instant::now();
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let _ = t;
    }

    pub fn read_rgba(&mut self) -> Result<(u32, u32, Vec<u8>)> {
        let target = self.target.as_ref().context("nothing rendered")?;
        let (w, h) = target.size;
        let bpr = (w * 4).div_ceil(256) * 256;
        let buf = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("readback"),
            });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let t = std::time::Instant::now();
        self.gpu.queue.submit(Some(enc.finish()));
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| anyhow::anyhow!("poll: {e:?}"))?;
        rx.recv()??;
        self.stats.gpu_wait_ms = t.elapsed().as_secs_f32() * 1000.0;
        let data = slice.get_mapped_range()?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for row in 0..h {
            let start = (row * bpr) as usize;
            out.extend_from_slice(&data[start..start + (w * 4) as usize]);
        }
        drop(data);
        buf.unmap();
        Ok((w, h, out))
    }
}
