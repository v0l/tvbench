use std::sync::Arc;

use glass_bench_core::Transfer;
use glass_bench_core::geom::{Color, Rect};
use glass_bench_render::tonemap::*;
use glass_bench_render::{Gpu, Painter, Renderer, VideoLayer};
use wgpu::util::DeviceExt;

const W: u32 = 320;
const H: u32 = 180;

struct Frame {
    w: u32,
    h: u32,
    y: Vec<u8>,
    uv: Vec<u8>,
}

impl Frame {
    fn from_nv12(w: u32, h: u32, raw: &[u8]) -> Frame {
        let ys = (w * h) as usize;
        Frame {
            w,
            h,
            y: raw[..ys].to_vec(),
            uv: raw[ys..ys + ys / 2].to_vec(),
        }
    }

    fn chroma_bilinear_f32(&self, px: u32, py: u32) -> (f64, f64) {
        let cw = (self.w / 2) as i64;
        let ch = (self.h / 2) as i64;
        let fx = (px as f32 + 0.5) / 2.0 - 0.5;
        let fy = (py as f32 + 0.5) / 2.0 - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let at = |cx: i64, cy: i64, c: usize| {
            let cx = cx.clamp(0, cw - 1);
            let cy = cy.clamp(0, ch - 1);
            self.uv[((cy * cw + cx) * 2) as usize + c] as f32 / 255.0
        };
        let mix = |a: f32, b: f32, t: f32| a * (1.0 - t) + b * t;
        let lerp2 = |c: usize| {
            let (a, b) = (x0 as i64, y0 as i64);
            let top = mix(at(a, b, c), at(a + 1, b, c), tx);
            let bot = mix(at(a, b + 1, c), at(a + 1, b + 1, c), tx);
            mix(top, bot, ty)
        };
        ((lerp2(0) * 255.0) as f64, (lerp2(1) * 255.0) as f64)
    }
}

fn clip(name: &str) -> Frame {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    Frame::from_nv12(W, H, &std::fs::read(path).unwrap())
}

fn ramp() -> Frame {
    let (w, h) = (256u32, 32u32);
    let mut y = vec![0u8; (w * h) as usize];
    for row in 0..h {
        for x in 0..w {
            y[(row * w + x) as usize] = x as u8;
        }
    }
    Frame {
        w,
        h,
        y,
        uv: vec![128; (w * h / 2) as usize],
    }
}

fn params(transfer: Transfer) -> ToneParams {
    let mut p = ToneParams::for_transfer(transfer);
    if transfer == Transfer::Pq {
        p.source_peak_nits = 1000.0;
    }
    p.display_peak_nits = 1000.0;
    p
}

struct FakeLayer {
    mapper: HdrVideoMapper,
    device: wgpu::Device,
    luma: wgpu::Texture,
    chroma: wgpu::Texture,
    params: ToneParams,
}

impl VideoLayer for FakeLayer {
    fn draw(&self, _pass: &mut wgpu::RenderPass<'_>, _w: f32, _h: f32) {}

    fn draw_hdr(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        _w: f32,
        _h: f32,
        display_peak: f32,
    ) -> bool {
        let mut p = self.params;
        p.display_peak_nits = display_peak as f64;
        self.mapper.draw(
            &self.device,
            pass,
            &self.luma,
            &self.chroma,
            &p,
            [1.0, 1.0, 0.0, 0.0],
        );
        true
    }
}

fn upload(g: &Gpu, w: u32, h: u32, f: wgpu::TextureFormat, d: &[u8]) -> wgpu::Texture {
    g.device.create_texture_with_data(
        &g.queue,
        &wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: f,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        d,
    )
}

fn render_hdr(f: &Frame, p: &ToneParams, ui: Option<(Rect, Color)>) -> Vec<[u32; 3]> {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut r = Renderer::new(gpu.clone()).unwrap();
    let layer = FakeLayer {
        mapper: HdrVideoMapper::new(&gpu.device),
        device: gpu.device.clone(),
        luma: upload(&gpu, f.w, f.h, wgpu::TextureFormat::R8Unorm, &f.y),
        chroma: upload(&gpu, f.w / 2, f.h / 2, wgpu::TextureFormat::Rg8Unorm, &f.uv),
        params: *p,
    };
    r.set_video(Some(Arc::new(layer)));
    r.set_hdr_output(Some(p.display_peak_nits as f32));
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: f.w,
            height: f.h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: HDR_OUTPUT_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut painter = Painter::new(f.w as f32, f.h as f32);
    if let Some((rect, color)) = ui {
        painter.fill(rect, 0.0, color);
    }
    r.render_to(&painter, Some((&view, HDR_OUTPUT_FORMAT)))
        .unwrap();
    read_rgb10(&gpu, &target, f.w, f.h)
}

fn read_rgb10(g: &Gpu, t: &wgpu::Texture, w: u32, h: u32) -> Vec<[u32; 3]> {
    let bpr = (w * 4).div_ceil(256) * 256;
    let buf = g.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bpr * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = g.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: t,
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
    g.queue.submit([enc.finish()]);
    let slice = buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    g.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range().unwrap();
    let mut out = Vec::new();
    for row in 0..h {
        for x in 0..w {
            let i = (row * bpr + x * 4) as usize;
            let v = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
            out.push([v & 0x3ff, (v >> 10) & 0x3ff, (v >> 20) & 0x3ff]);
        }
    }
    out
}

fn cpu_code<T: Real + Into<f64>>(
    f: &Frame,
    x: u32,
    y: u32,
    p: &ToneParams,
    chroma: (f64, f64),
) -> [f64; 3] {
    let lin = hdr_linear_pixel::<T>(
        f.y[(y * f.w + x) as usize] as f64,
        chroma.0,
        chroma.1,
        p,
        p.display_peak_nits,
    );
    pq_encode_scene_linear::<T>(lin).map(|c| c.into() * 1023.0)
}

fn nearest_chroma(f: &Frame, x: u32, y: u32) -> (f64, f64) {
    let cw = f.w / 2;
    let i = ((y / 2) * cw + x / 2) as usize * 2;
    (f.uv[i] as f64, f.uv[i + 1] as f64)
}

fn f32_vs_f64_spread_codes(f: &Frame, p: &ToneParams, bilinear: bool) -> f64 {
    let mut worst = 0.0f64;
    for y in 0..f.h {
        for x in 0..f.w {
            let c = if bilinear {
                f.chroma_bilinear_f32(x, y)
            } else {
                nearest_chroma(f, x, y)
            };
            let a = cpu_code::<f64>(f, x, y, p, c);
            let b = cpu_code::<f32>(f, x, y, p, c);
            for k in 0..3 {
                worst = worst.max((a[k] - b[k]).abs());
            }
        }
    }
    worst
}

fn round_to_f16(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let e = x.abs().log2().floor().max(-14.0);
    let q = 2f64.powf(e - 10.0);
    (x / q).round() * q
}

fn cpu_code_f16(f: &Frame, x: u32, y: u32, p: &ToneParams, chroma: (f64, f64)) -> [f64; 3] {
    let lin = hdr_linear_pixel::<f64>(
        f.y[(y * f.w + x) as usize] as f64,
        chroma.0,
        chroma.1,
        p,
        p.display_peak_nits,
    )
    .map(round_to_f16);
    pq_encode_scene_linear::<f64>(lin).map(|c| c * 1023.0)
}

fn f16_intermediate_codes(f: &Frame, p: &ToneParams, bilinear: bool) -> f64 {
    let mut worst = 0.0f64;
    for y in 0..f.h {
        for x in 0..f.w {
            let c = if bilinear {
                f.chroma_bilinear_f32(x, y)
            } else {
                nearest_chroma(f, x, y)
            };
            let a = cpu_code::<f64>(f, x, y, p, c);
            let b = cpu_code_f16(f, x, y, p, c);
            for k in 0..3 {
                worst = worst.max((a[k] - b[k]).abs());
            }
        }
    }
    worst
}

fn check(name: &str, f: &Frame, p: &ToneParams, bilinear: bool) {
    let got = render_hdr(f, p, None);
    let spread = f32_vs_f64_spread_codes(f, p, bilinear);
    let f16_codes = f16_intermediate_codes(f, p, bilinear);
    let tolerance = HDR_STORE_ERROR_CODES + spread + f16_codes;
    let mut worst = 0.0f64;
    for y in 0..f.h {
        for x in 0..f.w {
            let c = if bilinear {
                f.chroma_bilinear_f32(x, y)
            } else {
                nearest_chroma(f, x, y)
            };
            let want = cpu_code::<f64>(f, x, y, p, c);
            let g = got[(y * f.w + x) as usize];
            for k in 0..3 {
                worst = worst.max((g[k] as f64 - want[k]).abs());
            }
        }
    }
    eprintln!(
        "{name}: gpu vs f64 worst {worst:.3} codes, tolerance {tolerance:.3} = measured 10 bit store error bound {HDR_STORE_ERROR_CODES} + f32/f64 spread {spread:.3} + measured f16 intermediate {f16_codes:.3}"
    );
    assert!(worst <= tolerance, "{name}: {worst} > {tolerance}");
}

#[test]
fn pq_ramp_matches_the_cpu_reference_in_10_bit_codes() {
    check("pq ramp", &ramp(), &params(Transfer::Pq), false);
}

#[test]
fn hlg_ramp_matches_the_cpu_reference_in_10_bit_codes() {
    check("hlg ramp", &ramp(), &params(Transfer::Hlg), false);
}

#[test]
fn the_hdr_output_still_is_written_next_to_the_sdr_tone_map() {
    let f = clip("hdr10_320x180.nv12");
    let p = params(Transfer::Pq);
    let codes = render_hdr(&f, &p, None);
    let mut pq_signal = Vec::new();
    for c in &codes {
        pq_signal.extend(c.iter().map(|v| (v >> 2) as u8));
        pq_signal.push(255);
    }
    let sdr_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden/hdr10_tonemapped_320x180.png");
    let (_, _, sdr) = glass_bench_render::image_out::read_png(&sdr_path).unwrap();
    let mut both = Vec::new();
    for row in 0..f.h as usize {
        let s = row * f.w as usize * 4;
        both.extend_from_slice(&sdr[s..s + f.w as usize * 4]);
        both.extend_from_slice(&pq_signal[s..s + f.w as usize * 4]);
    }
    let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/media/hdr10-output-signal.png");
    if std::env::var("GLASS_BENCH_BLESS").is_ok() || !out.exists() {
        glass_bench_render::image_out::write_png(&out, f.w * 2, f.h, &both).unwrap();
    }
    let lit = pq_signal.chunks(4).filter(|c| c[0] > 8).count();
    assert!(lit > pq_signal.len() / 8);
}

#[test]
fn the_hdr10_clip_matches_the_cpu_reference_in_10_bit_codes() {
    check(
        "hdr10 clip",
        &clip("hdr10_320x180.nv12"),
        &params(Transfer::Pq),
        true,
    );
}

#[test]
fn the_hlg_clip_matches_the_cpu_reference_in_10_bit_codes() {
    check(
        "hlg clip",
        &clip("hlg_320x180.nv12"),
        &params(Transfer::Hlg),
        true,
    );
}

#[test]
fn hdr10_at_its_own_peak_with_a_matching_display_is_not_tone_mapped() {
    let p = params(Transfer::Pq);
    let lin = hdr_linear_pixel::<f64>(235.0, 128.0, 128.0, &p, 1000.0);
    let nits = lin.map(|c| c * SDR_REFERENCE_WHITE_NITS);
    for n in nits {
        assert!((n - 1000.0).abs() < 1.0, "{n}");
    }
}

#[test]
fn a_dimmer_display_rolls_off_with_the_bt2390_curve() {
    let p = params(Transfer::Pq);
    let lin = hdr_linear_pixel::<f64>(235.0, 128.0, 128.0, &p, 600.0);
    for c in lin {
        assert!((c * SDR_REFERENCE_WHITE_NITS - 600.0).abs() < 1.0);
    }
}

#[test]
fn a_translucent_ui_pixel_composites_over_the_video_in_linear_light() {
    let f = clip("hdr10_320x180.nv12");
    let p = params(Transfer::Pq);
    let rect = Rect::new(100.0, 60.0, 80.0, 40.0);
    let color = Color::new(0.8, 0.3, 0.1, 0.5);
    let got = render_hdr(&f, &p, Some((rect, color)));
    let (x, y) = (140u32, 80u32);
    let c = f.chroma_bilinear_f32(x, y);
    let video = hdr_linear_pixel::<f64>(
        f.y[(y * f.w + x) as usize] as f64,
        c.0,
        c.1,
        &p,
        p.display_peak_nits,
    );
    let ui_rgba = |step: f64| {
        [
            color.r as f64 + step / 255.0,
            color.g as f64 + step / 255.0,
            color.b as f64 + step / 255.0,
            color.a as f64,
        ]
    };
    let code = |step: f64| {
        pq_encode_scene_linear::<f64>(compose_pixel::<f64>(video, ui_rgba(step)))
            .map(|c| c * 1023.0)
    };
    let centre = code(0.0);
    let one_byte_step = code(1.0);
    let ui_quantisation = (0..3)
        .map(|k| (one_byte_step[k] - centre[k]).abs())
        .fold(0.0f64, f64::max);
    let tolerance = HDR_STORE_ERROR_CODES + ui_quantisation;
    let g = got[(y * f.w + x) as usize];
    for k in 0..3 {
        let d = (g[k] as f64 - centre[k]).abs();
        assert!(
            d <= tolerance,
            "channel {k}: {d} > {tolerance} (gpu {g:?} cpu {centre:?})"
        );
    }
    let outside = got[(10 * f.w + 10) as usize];
    let want = cpu_code::<f64>(&f, 10, 10, &p, f.chroma_bilinear_f32(10, 10));
    for k in 0..3 {
        assert!((outside[k] as f64 - want[k]).abs() <= HDR_STORE_ERROR_CODES);
    }
}
