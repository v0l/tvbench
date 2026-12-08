use glass_bench_core::Transfer;
use wgpu::util::DeviceExt;

pub const SDR_REFERENCE_WHITE_NITS: f64 = 203.0;
pub const FALLBACK_SOURCE_PEAK_NITS: f64 = 1000.0;
pub const HLG_NOMINAL_PEAK_NITS: f64 = 1000.0;
pub const HLG_SYSTEM_GAMMA: f64 = 1.2;
pub const PQ_PEAK_NITS: f64 = 10000.0;
pub const HDR_OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgb10a2Unorm;
pub const HDR_VIDEO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub const DEFAULT_DISPLAY_PEAK_NITS: f64 = 1000.0;
pub const HDR_STORE_ERROR_CODES: f64 = 1.0;

const KR: f64 = 0.2627;
const KG: f64 = 0.6780;
const KB: f64 = 0.0593;

const BT2020_TO_BT709: [[f64; 3]; 3] = [
    [1.6605, -0.5876, -0.0728],
    [-0.1246, 1.1329, -0.0083],
    [-0.0182, -0.1006, 1.1187],
];

const BT709_TO_BT2020: [[f64; 3]; 3] = [
    [0.6274, 0.3293, 0.0433],
    [0.0691, 0.9195, 0.0114],
    [0.0164, 0.0880, 0.8956],
];

const PQ_M1: f64 = 2610.0 / 16384.0;
const PQ_M2: f64 = 2523.0 / 4096.0 * 128.0;
const PQ_C1: f64 = 3424.0 / 4096.0;
const PQ_C2: f64 = 2413.0 / 4096.0 * 32.0;
const PQ_C3: f64 = 2392.0 / 4096.0 * 32.0;

const HLG_A: f64 = 0.17883277;
const HLG_B: f64 = 0.28466892;
const HLG_C: f64 = 0.55991073;

pub trait Real:
    Copy
    + PartialOrd
    + std::ops::Add<Output = Self>
    + std::ops::Sub<Output = Self>
    + std::ops::Mul<Output = Self>
    + std::ops::Div<Output = Self>
{
    fn k(v: f64) -> Self;
    fn powf(self, e: Self) -> Self;
    fn exp(self) -> Self;
}

impl Real for f32 {
    fn k(v: f64) -> f32 {
        v as f32
    }
    fn powf(self, e: f32) -> f32 {
        f32::powf(self, e)
    }
    fn exp(self) -> f32 {
        f32::exp(self)
    }
}

impl Real for f64 {
    fn k(v: f64) -> f64 {
        v
    }
    fn powf(self, e: f64) -> f64 {
        f64::powf(self, e)
    }
    fn exp(self) -> f64 {
        f64::exp(self)
    }
}

fn clamp<T: Real>(x: T, lo: f64, hi: f64) -> T {
    let (lo, hi) = (T::k(lo), T::k(hi));
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

fn max<T: Real>(a: T, b: T) -> T {
    if a > b { a } else { b }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneParams {
    pub transfer: Transfer,
    pub source_peak_nits: f64,
    pub source_min_nits: f64,
    pub target_white_nits: f64,
    pub display_peak_nits: f64,
    pub full_range: bool,
}

impl ToneParams {
    pub fn for_transfer(transfer: Transfer) -> ToneParams {
        ToneParams {
            transfer,
            source_peak_nits: FALLBACK_SOURCE_PEAK_NITS,
            source_min_nits: 0.0,
            target_white_nits: SDR_REFERENCE_WHITE_NITS,
            display_peak_nits: DEFAULT_DISPLAY_PEAK_NITS,
            full_range: false,
        }
    }

    pub fn from_metadata(
        transfer: Transfer,
        mastering_nits: Option<(f64, f64)>,
        content_peak_nits: Option<f64>,
    ) -> Option<ToneParams> {
        if transfer == Transfer::Sdr {
            return None;
        }
        let mut p = ToneParams::for_transfer(transfer);
        if transfer == Transfer::Pq {
            if let Some((max, min)) = mastering_nits {
                p.source_peak_nits = max;
                p.source_min_nits = min;
            }
            if let Some(peak) = content_peak_nits {
                p.source_peak_nits = peak;
            }
        }
        Some(p)
    }

    pub fn uniform(&self, crop: [f32; 4]) -> [f32; 12] {
        [
            match self.transfer {
                Transfer::Hlg => 1.0,
                _ => 0.0,
            },
            self.source_peak_nits as f32,
            self.source_min_nits as f32,
            self.target_white_nits as f32,
            if self.full_range { 1.0 } else { 0.0 },
            0.0,
            0.0,
            0.0,
            crop[0],
            crop[1],
            crop[2],
            crop[3],
        ]
    }
}

pub fn pq_eotf<T: Real>(e: T) -> T {
    let p = clamp(e, 0.0, 1.0).powf(T::k(1.0 / PQ_M2));
    let num = max(p - T::k(PQ_C1), T::k(0.0));
    let den = T::k(PQ_C2) - T::k(PQ_C3) * p;
    (num / den).powf(T::k(1.0 / PQ_M1))
}

pub fn pq_inverse_eotf<T: Real>(y: T) -> T {
    let p = clamp(y, 0.0, 1.0).powf(T::k(PQ_M1));
    ((T::k(PQ_C1) + T::k(PQ_C2) * p) / (T::k(1.0) + T::k(PQ_C3) * p)).powf(T::k(PQ_M2))
}

pub fn hlg_inverse_oetf<T: Real>(e: T) -> T {
    let e = clamp(e, 0.0, 1.0);
    if e <= T::k(0.5) {
        e * e / T::k(3.0)
    } else {
        (((e - T::k(HLG_C)) / T::k(HLG_A)).exp() + T::k(HLG_B)) / T::k(12.0)
    }
}

pub fn bt2390_eetf<T: Real>(y_nits: T, source_peak: f64, source_min: f64, target_max: f64) -> T {
    if target_max >= source_peak {
        return if y_nits < T::k(source_peak) {
            y_nits
        } else {
            T::k(source_peak)
        };
    }
    let lw = pq_inverse_eotf(T::k(source_peak / PQ_PEAK_NITS));
    let lb = pq_inverse_eotf(T::k(source_min / PQ_PEAK_NITS));
    let tmax = pq_inverse_eotf(T::k(target_max / PQ_PEAK_NITS));
    let tmin = pq_inverse_eotf(T::k(0.0));
    let span = lw - lb;
    let e1 = clamp(
        (pq_inverse_eotf(y_nits / T::k(PQ_PEAK_NITS)) - lb) / span,
        0.0,
        1.0,
    );
    let max_lum = (tmax - lb) / span;
    let min_lum = (tmin - lb) / span;
    let ks = T::k(1.5) * max_lum - T::k(0.5);
    let e2 = if e1 < ks {
        e1
    } else {
        let one = T::k(1.0);
        let t = (e1 - ks) / (one - ks);
        let t2 = t * t;
        let t3 = t2 * t;
        (T::k(2.0) * t3 - T::k(3.0) * t2 + one) * ks
            + (t3 - T::k(2.0) * t2 + t) * (one - ks)
            + (T::k(3.0) * t2 - T::k(2.0) * t3) * max_lum
    };
    let one_minus = T::k(1.0) - e2;
    let sq = one_minus * one_minus;
    let e3 = e2 + min_lum * sq * sq;
    let e4 = e3 * span + lb;
    pq_eotf(e4) * T::k(PQ_PEAK_NITS)
}

pub fn ycbcr_to_bt2020_nonlinear<T: Real>(y: f64, cb: f64, cr: f64, full_range: bool) -> [T; 3] {
    let (yn, cbn, crn) = if full_range {
        (
            T::k(y / 255.0),
            T::k(cb / 255.0 - 128.0 / 255.0),
            T::k(cr / 255.0 - 128.0 / 255.0),
        )
    } else {
        (
            T::k((y - 16.0) / 219.0),
            T::k((cb - 128.0) / 224.0),
            T::k((cr - 128.0) / 224.0),
        )
    };
    let r = yn + T::k(2.0 * (1.0 - KR)) * crn;
    let b = yn + T::k(2.0 * (1.0 - KB)) * cbn;
    let g = (yn - T::k(KR) * r - T::k(KB) * b) / T::k(KG);
    [clamp(r, 0.0, 1.0), clamp(g, 0.0, 1.0), clamp(b, 0.0, 1.0)]
}

pub fn display_light_nits<T: Real>(nonlinear: [T; 3], transfer: Transfer) -> [T; 3] {
    match transfer {
        Transfer::Hlg => {
            let s = nonlinear.map(hlg_inverse_oetf);
            let ys = T::k(KR) * s[0] + T::k(KG) * s[1] + T::k(KB) * s[2];
            let gain = T::k(HLG_NOMINAL_PEAK_NITS)
                * max(ys, T::k(1e-10)).powf(T::k(HLG_SYSTEM_GAMMA - 1.0));
            s.map(|c| c * gain)
        }
        _ => nonlinear.map(|c| pq_eotf(c) * T::k(PQ_PEAK_NITS)),
    }
}

pub fn hdr_linear_pixel<T: Real>(
    y: f64,
    cb: f64,
    cr: f64,
    p: &ToneParams,
    display_peak: f64,
) -> [T; 3] {
    let nonlinear = ycbcr_to_bt2020_nonlinear::<T>(y, cb, cr, p.full_range);
    let light = display_light_nits(nonlinear, p.transfer);
    let luma = T::k(KR) * light[0] + T::k(KG) * light[1] + T::k(KB) * light[2];
    let scale = if luma > T::k(1e-6) {
        bt2390_eetf(luma, p.source_peak_nits, p.source_min_nits, display_peak) / luma
    } else {
        T::k(0.0)
    };
    light.map(|c| c * scale / T::k(SDR_REFERENCE_WHITE_NITS))
}

pub fn pq_encode_scene_linear<T: Real>(linear: [T; 3]) -> [T; 3] {
    linear.map(|c| pq_inverse_eotf(c * T::k(SDR_REFERENCE_WHITE_NITS / PQ_PEAK_NITS)))
}

pub fn srgb_eotf<T: Real>(e: T) -> T {
    let e = clamp(e, 0.0, 1.0);
    if e <= T::k(0.04045) {
        e / T::k(12.92)
    } else {
        ((e + T::k(0.055)) / T::k(1.055)).powf(T::k(2.4))
    }
}

pub fn compose_pixel<T: Real>(video_linear2020: [T; 3], ui_straight_srgb_rgba: [T; 4]) -> [T; 3] {
    let a = ui_straight_srgb_rgba[3];
    let lin = [0, 1, 2].map(|i| srgb_eotf(ui_straight_srgb_rgba[i]));
    let m = BT709_TO_BT2020;
    let ui =
        [0, 1, 2].map(|i| T::k(m[i][0]) * lin[0] + T::k(m[i][1]) * lin[1] + T::k(m[i][2]) * lin[2]);
    [0, 1, 2].map(|i| ui[i] * a + video_linear2020[i] * (T::k(1.0) - a))
}

pub fn tone_map_linear<T: Real>(y: f64, cb: f64, cr: f64, p: &ToneParams) -> [T; 3] {
    let nonlinear = ycbcr_to_bt2020_nonlinear::<T>(y, cb, cr, p.full_range);
    let light = display_light_nits(nonlinear, p.transfer);
    let luma = T::k(KR) * light[0] + T::k(KG) * light[1] + T::k(KB) * light[2];
    let scale = if luma > T::k(1e-6) {
        bt2390_eetf(
            luma,
            p.source_peak_nits,
            p.source_min_nits,
            p.target_white_nits,
        ) / luma
    } else {
        T::k(0.0)
    };
    let sdr = light.map(|c| c * scale / T::k(p.target_white_nits));
    let m = BT2020_TO_BT709;
    let row = |i: usize| T::k(m[i][0]) * sdr[0] + T::k(m[i][1]) * sdr[1] + T::k(m[i][2]) * sdr[2];
    [0, 1, 2].map(row)
}

pub fn srgb_oetf<T: Real>(l: T) -> T {
    let l = clamp(l, 0.0, 1.0);
    if l <= T::k(0.0031308) {
        l * T::k(12.92)
    } else {
        T::k(1.055) * l.powf(T::k(1.0 / 2.4)) - T::k(0.055)
    }
}

pub fn tone_map_pixel<T: Real>(y: f64, cb: f64, cr: f64, p: &ToneParams) -> [T; 3] {
    tone_map_linear::<T>(y, cb, cr, p).map(srgb_oetf)
}

pub fn quantise(v: f64) -> u8 {
    (v * 255.0 + 0.5).floor().clamp(0.0, 255.0) as u8
}

pub fn untonemapped_bt709_pixel(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let yn = (y as f64 - 16.0) / 219.0;
    let cbn = (cb as f64 - 128.0) / 224.0;
    let crn = (cr as f64 - 128.0) / 224.0;
    let r = yn + 1.5748 * crn;
    let g = yn - 0.1873 * cbn - 0.4681 * crn;
    let b = yn + 1.8556 * cbn;
    [r, g, b].map(|c| quantise(c.clamp(0.0, 1.0)))
}

pub struct ToneMapper {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

const COMMON_WGSL: &str = include_str!("shaders/tonemap_common.wgsl");

pub struct HdrVideoMapper(ToneMapper);

impl HdrVideoMapper {
    pub fn new(device: &wgpu::Device) -> HdrVideoMapper {
        HdrVideoMapper(ToneMapper::with_shader(
            device,
            HDR_VIDEO_FORMAT,
            include_str!("shaders/tonemap_hdr.wgsl"),
        ))
    }

    pub fn draw(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        luma: &wgpu::Texture,
        chroma: &wgpu::Texture,
        params: &ToneParams,
        crop: [f32; 4],
    ) {
        let mut p = *params;
        p.target_white_nits = params.display_peak_nits;
        self.0.draw(device, pass, luma, chroma, &p, crop);
    }
}

pub struct HdrComposer {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

impl HdrComposer {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> HdrComposer {
        let source = format!("{COMMON_WGSL}\n{}", include_str!("shaders/hdr_output.wgsl"));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hdr_output"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hdr_output"),
            entries: &[tex(0), tex(1)],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hdr_output"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hdr_output"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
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
        HdrComposer { layout, pipeline }
    }

    pub fn compose(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        video: &wgpu::TextureView,
        ui: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hdr_output"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(video),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(ui),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hdr_output"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

impl ToneMapper {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> ToneMapper {
        ToneMapper::with_shader(
            device,
            target_format,
            include_str!("shaders/tonemap_sdr.wgsl"),
        )
    }

    fn with_shader(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        body: &str,
    ) -> ToneMapper {
        Self::with_shader_extra(device, target_format, body, false)
    }

    pub(crate) fn with_shader_extra(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        body: &str,
        extra: bool,
    ) -> ToneMapper {
        let source = format!("{COMMON_WGSL}\n{body}");
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tonemap"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let mut layout_entries = vec![
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            tex(1),
            tex(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ];
        if extra {
            layout_entries.push(wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            });
        }
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tonemap"),
            entries: &layout_entries,
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tonemap"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tonemap"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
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
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        ToneMapper {
            pipeline,
            layout,
            sampler,
        }
    }

    pub fn draw(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        luma: &wgpu::Texture,
        chroma: &wgpu::Texture,
        params: &ToneParams,
        crop: [f32; 4],
    ) {
        self.draw_ext(device, pass, luma, chroma, params, crop, None);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_ext(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        luma: &wgpu::Texture,
        chroma: &wgpu::Texture,
        params: &ToneParams,
        crop: [f32; 4],
        extra: Option<&[u8]>,
    ) {
        let uniform = params.uniform(crop);
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("tonemap_params"),
            contents: bytemuck::cast_slice(&uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let extra_buffer = extra.map(|bytes| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tonemap_extra"),
                contents: bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            })
        });
        let yv = luma.create_view(&Default::default());
        let uv = chroma.create_view(&Default::default());
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&yv),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&uv),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(&self.sampler),
            },
        ];
        if let Some(b) = &extra_buffer {
            entries.push(wgpu::BindGroupEntry {
                binding: 4,
                resource: b.as_entire_binding(),
            });
        }
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tonemap"),
            layout: &self.layout,
            entries: &entries,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..6, 0..1);
    }
}
