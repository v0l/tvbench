use tv_core::colour::Transfer;
use tv_render::tonemap::*;
use wgpu::util::DeviceExt;

pub fn gpu() -> tv_render::Gpu {
    tv_render::Gpu::headless().unwrap()
}

pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub y: Vec<u8>,
    pub uv: Vec<u8>,
}

impl Frame {
    pub fn from_nv12(w: u32, h: u32, raw: &[u8]) -> Frame {
        let ys = (w * h) as usize;
        Frame {
            w,
            h,
            y: raw[..ys].to_vec(),
            uv: raw[ys..ys + ys / 2].to_vec(),
        }
    }

    pub fn bilinear_chroma_f32(&self, px: u32, py: u32) -> (f64, f64) {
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

    pub fn bilinear_chroma(&self, x: u32, y: u32) -> (f64, f64) {
        self.bilinear_chroma_at(x as f64, y as f64)
    }

    pub fn bilinear_chroma_at(&self, px: f64, py: f64) -> (f64, f64) {
        self.bilinear_chroma_q2(px, py, 0.0)
    }

    pub fn bilinear_chroma_q(&self, x: u32, y: u32, steps: f64) -> (f64, f64) {
        self.bilinear_chroma_q2(x as f64, y as f64, steps)
    }

    pub fn bilinear_chroma_q2(&self, x: f64, y: f64, steps: f64) -> (f64, f64) {
        let cw = (self.w / 2) as i64;
        let ch = (self.h / 2) as i64;
        let fx = (x + 0.5) / 2.0 - 0.5;
        let fy = (y + 0.5) / 2.0 - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let q = |t: f64| {
            if steps > 0.0 {
                (t * steps).round() / steps
            } else {
                t
            }
        };
        let (tx, ty) = (q(tx), q(ty));
        let at = |cx: i64, cy: i64, c: usize| {
            let cx = cx.clamp(0, cw - 1);
            let cy = cy.clamp(0, ch - 1);
            self.uv[((cy * cw + cx) * 2) as usize + c] as f64
        };
        let mix = |c: usize| {
            let (a, b) = (x0 as i64, y0 as i64);
            let top = at(a, b, c) * (1.0 - tx) + at(a + 1, b, c) * tx;
            let bot = at(a, b + 1, c) * (1.0 - tx) + at(a + 1, b + 1, c) * tx;
            top * (1.0 - ty) + bot * ty
        };
        (mix(0), mix(1))
    }

    pub fn sample(&self, x: u32, y: u32) -> (u8, u8, u8) {
        let cw = self.w / 2;
        let i = ((y / 2) * cw + x / 2) as usize * 2;
        (
            self.y[(y * self.w + x) as usize],
            self.uv[i],
            self.uv[i + 1],
        )
    }
}

fn upload(
    g: &tv_render::Gpu,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
    data: &[u8],
) -> wgpu::Texture {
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
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        data,
    )
}

pub fn render_gpu(g: &tv_render::Gpu, f: &Frame, p: &ToneParams) -> Vec<u8> {
    let luma = upload(g, f.w, f.h, wgpu::TextureFormat::R8Unorm, &f.y);
    let chroma = upload(g, f.w / 2, f.h / 2, wgpu::TextureFormat::Rg8Unorm, &f.uv);
    let target = g.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: f.w,
            height: f.h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let bpr = (f.w * 4).div_ceil(256) * 256;
    let buffer = g.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bpr * f.h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let tm = ToneMapper::new(&g.device, wgpu::TextureFormat::Rgba8Unorm);
    let mut enc = g.device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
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
        tm.draw(
            &g.device,
            &mut pass,
            &luma,
            &chroma,
            p,
            [1.0, 1.0, 0.0, 0.0],
        );
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bpr),
                rows_per_image: Some(f.h),
            },
        },
        wgpu::Extent3d {
            width: f.w,
            height: f.h,
            depth_or_array_layers: 1,
        },
    );
    g.queue.submit([enc.finish()]);
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    g.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range().unwrap();
    let mut out = Vec::new();
    for row in 0..f.h {
        let s = (row * bpr) as usize;
        out.extend_from_slice(&data[s..s + (f.w * 4) as usize]);
    }
    out
}

pub fn cpu_f64_bilinear_q(f: &Frame, p: &ToneParams, steps: f64) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for y in 0..f.h {
        for x in 0..f.w {
            let (cb, cr) = f.bilinear_chroma_q(x, y, steps);
            let yy = f.y[(y * f.w + x) as usize];
            out.push(tone_map_pixel::<f64>(yy as f64, cb, cr, p));
        }
    }
    out
}

pub fn cpu_f64_bilinear(f: &Frame, p: &ToneParams) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for y in 0..f.h {
        for x in 0..f.w {
            let (cb, cr) = f.bilinear_chroma(x, y);
            let yy = f.y[(y * f.w + x) as usize];
            out.push(tone_map_pixel::<f64>(yy as f64, cb, cr, p));
        }
    }
    out
}

pub fn cpu_f32_bilinear(f: &Frame, p: &ToneParams) -> Vec<[f32; 3]> {
    let mut out = Vec::new();
    for y in 0..f.h {
        for x in 0..f.w {
            let (cb, cr) = f.bilinear_chroma_f32(x, y);
            let yy = f.y[(y * f.w + x) as usize];
            out.push(tone_map_pixel::<f32>(yy as f64, cb, cr, p));
        }
    }
    out
}

pub fn cpu_f64(f: &Frame, p: &ToneParams) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for y in 0..f.h {
        for x in 0..f.w {
            let (yy, cb, cr) = f.sample(x, y);
            out.push(tone_map_pixel::<f64>(yy as f64, cb as f64, cr as f64, p));
        }
    }
    out
}

pub fn cpu_f32(f: &Frame, p: &ToneParams) -> Vec<[f32; 3]> {
    let mut out = Vec::new();
    for y in 0..f.h {
        for x in 0..f.w {
            let (yy, cb, cr) = f.sample(x, y);
            out.push(tone_map_pixel::<f32>(yy as f64, cb as f64, cr as f64, p));
        }
    }
    out
}

pub fn ramp_frame(chroma: &[(u8, u8)]) -> Frame {
    let band = 16u32;
    let w = 256u32;
    let h = band * chroma.len() as u32;
    let mut y = vec![0u8; (w * h) as usize];
    for row in 0..h {
        for x in 0..w {
            y[(row * w + x) as usize] = x as u8;
        }
    }
    let mut uv = Vec::new();
    for row in 0..h / 2 {
        let (cb, cr) = chroma[(row * 2 / band) as usize];
        for _ in 0..w / 2 {
            uv.push(cb);
            uv.push(cr);
        }
    }
    Frame { w, h, y, uv }
}

pub fn chroma_set() -> Vec<(u8, u8)> {
    vec![
        (128, 128),
        (90, 160),
        (170, 100),
        (110, 200),
        (200, 130),
        (60, 90),
    ]
}

pub fn interior(f: &Frame, x: u32, y: u32) -> bool {
    let band = 16;
    let in_band = y % band;
    (2..band - 2).contains(&in_band) && x >= 1 && x < f.w - 1 && y >= 1
}

#[test]
fn pq_curve_matches_published_anchor_points() {
    assert!((pq_eotf(1.0f64) - 1.0).abs() < 1e-9);
    assert!(pq_eotf(0.0f64).abs() < 1e-12);
    let code_100 = pq_inverse_eotf(100.0f64 / 10000.0);
    assert!((code_100 - 0.5081).abs() < 5e-4, "{code_100}");
    let code_203 = pq_inverse_eotf(203.0f64 / 10000.0);
    assert!((code_203 - 0.5806).abs() < 5e-4, "{code_203}");
    for v in [0.01f64, 0.1, 0.5, 0.9, 1.0] {
        assert!((pq_inverse_eotf(pq_eotf(v)) - v).abs() < 1e-9);
    }
}

#[test]
fn hlg_reference_white_is_203_nits_at_75_percent_signal() {
    let p = ToneParams::for_transfer(Transfer::Hlg);
    let light = display_light_nits::<f64>([0.75, 0.75, 0.75], Transfer::Hlg);
    for c in light {
        assert!((c - 203.0).abs() < 1.0, "{c}");
    }
    assert!((hlg_inverse_oetf(0.5f64) - 1.0 / 12.0).abs() < 1e-12);
    assert!((hlg_inverse_oetf(1.0f64) - 1.0).abs() < 1e-6);
    assert_eq!(p.source_peak_nits, HLG_NOMINAL_PEAK_NITS);
}

#[test]
fn bt2390_is_identity_below_the_knee_continuous_and_monotonic() {
    let (peak, min, target) = (1000.0, 0.0, 203.0);
    for nits in [0.5f64, 1.0, 5.0, 20.0, 50.0] {
        let out = bt2390_eetf(nits, peak, min, target);
        assert!((out - nits).abs() / nits < 1e-6, "{nits} -> {out}");
    }
    let at_peak = bt2390_eetf(peak, peak, min, target);
    assert!((at_peak - target).abs() < 1e-6, "{at_peak}");
    let mut last = 0.0;
    let mut n = 0.1f64;
    while n < peak {
        let v = bt2390_eetf(n, peak, min, target);
        assert!(v >= last - 1e-9, "not monotonic at {n}");
        assert!(v <= target + 1e-6);
        last = v;
        n *= 1.01;
    }
}

#[test]
fn black_stays_black_and_peak_white_reaches_full_scale() {
    let p = ToneParams::for_transfer(Transfer::Pq);
    let black = tone_map_pixel::<f64>(16.0, 128.0, 128.0, &p);
    assert!(black.iter().all(|c| quantise(*c) == 0), "{black:?}");
    let white = tone_map_pixel::<f64>(235.0, 128.0, 128.0, &p);
    assert!(white.iter().all(|c| quantise(*c) == 255), "{white:?}");
}

#[test]
fn rounding_in_f32_against_f64_is_the_measured_tolerance() {
    let (spread, _) = cpu_spread_code_units();
    eprintln!("f32 against f64 reference, max spread {spread:.4} code units");
    assert!(spread < 1.0, "{spread}");
}

fn all_params() -> Vec<ToneParams> {
    let mut v = vec![
        ToneParams::for_transfer(Transfer::Pq),
        ToneParams::for_transfer(Transfer::Hlg),
    ];
    let mut dark = ToneParams::for_transfer(Transfer::Pq);
    dark.source_peak_nits = 4000.0;
    dark.source_min_nits = 0.005;
    v.push(dark);
    let mut full = ToneParams::for_transfer(Transfer::Pq);
    full.full_range = true;
    full.source_peak_nits = 600.0;
    v.push(full);
    v
}

pub fn cpu_spread_code_units() -> (f64, f64) {
    let f = ramp_frame(&chroma_set());
    let mut worst = 0.0f64;
    let mut sum = 0.0f64;
    let mut n = 0.0f64;
    for p in all_params() {
        let a = cpu_f64(&f, &p);
        let b = cpu_f32(&f, &p);
        for (x, y) in a.iter().zip(&b) {
            for i in 0..3 {
                let d = (x[i] - y[i] as f64).abs() * 255.0;
                worst = worst.max(d);
                sum += d;
                n += 1.0;
            }
        }
    }
    (worst, sum / n)
}

#[test]
fn gpu_matches_the_cpu_reference_within_the_measured_float_spread() {
    let g = gpu();
    let (spread, _) = cpu_spread_code_units();
    let tolerance = 0.5 + spread;
    eprintln!(
        "tolerance {tolerance:.4} code units = half an 8 bit step (output rounding) + measured f32 vs f64 spread {spread:.4}"
    );
    let f = ramp_frame(&chroma_set());
    for p in all_params() {
        let gpu_px = render_gpu(&g, &f, &p);
        let reference = cpu_f64(&f, &p);
        let mut worst = 0.0f64;
        let mut count = 0usize;
        for y in 0..f.h {
            for x in 0..f.w {
                if !interior(&f, x, y) {
                    continue;
                }
                let want = reference[(y * f.w + x) as usize];
                let i = ((y * f.w + x) * 4) as usize;
                for c in 0..3 {
                    let d = (gpu_px[i + c] as f64 - want[c] * 255.0).abs();
                    worst = worst.max(d);
                    count += 1;
                }
            }
        }
        eprintln!("{:?} gpu worst {worst:.3} over {count}", p.transfer);
        assert!(worst <= tolerance, "{:?}: {worst} > {tolerance}", p);
    }
}

fn golden_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn clip(name: &str) -> Frame {
    let raw = std::fs::read(golden_dir().join(name)).unwrap();
    Frame::from_nv12(320, 180, &raw)
}

fn clip_params(transfer: Transfer) -> ToneParams {
    let mut p = ToneParams::for_transfer(transfer);
    if transfer == Transfer::Pq {
        let info = tv_core::colour::ColourInfo::from_caps(
            Some("bt2100-pq"),
            Some("34000:16000:13250:34500:7500:3000:15635:16450:10000000:1"),
            Some("1000:400"),
        )
        .unwrap();
        p = ToneParams::from_colour(&info).unwrap();
    }
    p
}

fn to_rgba(px: &[[f64; 3]]) -> Vec<u8> {
    px.iter()
        .flat_map(|c| [quantise(c[0]), quantise(c[1]), quantise(c[2]), 255])
        .collect()
}

fn naive_rgba(f: &Frame) -> Vec<u8> {
    let mut out = Vec::new();
    for y in 0..f.h {
        for x in 0..f.w {
            let (yy, cb, cr) = f.sample(x, y);
            let c = untonemapped_bt709_pixel(yy, cb, cr);
            out.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    out
}

fn mean_luma(rgba: &[u8]) -> f64 {
    let n = rgba.len() / 4;
    rgba.chunks(4)
        .map(|c| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64)
        .sum::<f64>()
        / n as f64
}

fn contrast_spread(rgba: &[u8]) -> f64 {
    let mean = mean_luma(rgba);
    let var = rgba
        .chunks(4)
        .map(|c| {
            let l = 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
            (l - mean) * (l - mean)
        })
        .sum::<f64>()
        / (rgba.len() / 4) as f64;
    var.sqrt()
}

#[test]
fn real_hdr10_and_hlg_clips_match_the_cpu_reference_on_the_gpu() {
    let g = gpu();
    for (name, transfer) in [
        ("hdr10_320x180.nv12", Transfer::Pq),
        ("hlg_320x180.nv12", Transfer::Hlg),
    ] {
        let f = clip(name);
        let p = clip_params(transfer);
        let want = cpu_f64_bilinear(&f, &p);
        let want32 = cpu_f32_bilinear(&f, &p);
        let spread = want
            .iter()
            .zip(&want32)
            .flat_map(|(a, b)| (0..3).map(move |i| (a[i] - b[i] as f64).abs() * 255.0))
            .fold(0.0f64, f64::max);
        let got = render_gpu(&g, &f, &p);
        let mut worst = 0.0f64;
        let mut sum = 0.0f64;
        let mut n = 0.0f64;
        for (i, w) in want.iter().enumerate() {
            for c in 0..3 {
                let d = (got[i * 4 + c] as f64 - w[c] * 255.0).abs();
                worst = worst.max(d);
                sum += d;
                n += 1.0;
            }
        }
        eprintln!(
            "{name} gpu vs f64 worst {worst:.3} mean {:.4} f32 spread {spread:.4}",
            sum / n
        );
        let tolerance = 0.5 + spread;
        eprintln!(
            "{name} tolerance {tolerance:.4} = half an 8 bit step + f32 vs f64 spread {spread:.4}"
        );
        assert!(worst <= tolerance, "{name}: worst {worst} > {tolerance}");
    }
}

#[test]
fn tone_mapped_hdr_is_not_washed_out_and_matches_golden() {
    let g = gpu();
    let f = clip("hdr10_320x180.nv12");
    let p = clip_params(Transfer::Pq);
    let after = render_gpu(&g, &f, &p);
    let before = naive_rgba(&f);
    let (b_mean, a_mean) = (mean_luma(&before), mean_luma(&after));
    let (b_sd, a_sd) = (contrast_spread(&before), contrast_spread(&after));
    eprintln!(
        "mean luma before {b_mean:.1} after {a_mean:.1}, contrast before {b_sd:.1} after {a_sd:.1}"
    );
    assert!(a_sd > b_sd * 1.5, "tone mapping must restore contrast");
    let path = golden_dir().join("hdr10_tonemapped_320x180.png");
    if std::env::var("TVBENCH_BLESS").is_ok() || !path.exists() {
        tv_render::image_out::write_png(&path, f.w, f.h, &after).unwrap();
        let mut both = Vec::new();
        for row in 0..f.h as usize {
            let s = row * f.w as usize * 4;
            both.extend_from_slice(&before[s..s + f.w as usize * 4]);
            both.extend_from_slice(&after[s..s + f.w as usize * 4]);
        }
        let stills = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/media/hdr10-before-after.png");
        tv_render::image_out::write_png(&stills, f.w * 2, f.h, &both).unwrap();
        return;
    }
    let (gw, gh, want) = tv_render::image_out::read_png(&path).unwrap();
    assert_eq!((gw, gh), (f.w, f.h));
    let d = tv_render::image_out::diff(&after, &want, 1);
    eprintln!("golden spread {d:?}");
    assert!(d.bad_fraction <= 0.0005, "{d:?}");
}

#[test]
fn the_cpu_reference_alone_matches_the_golden_within_rounding() {
    let f = clip("hdr10_320x180.nv12");
    let p = clip_params(Transfer::Pq);
    let cpu = to_rgba(&cpu_f64_bilinear(&f, &p));
    let path = golden_dir().join("hdr10_tonemapped_320x180.png");
    if !path.exists() {
        return;
    }
    let (_, _, want) = tv_render::image_out::read_png(&path).unwrap();
    let d = tv_render::image_out::diff(&cpu, &want, 1);
    eprintln!("cpu vs golden {d:?}");
    assert!(d.bad_fraction <= 0.0005, "{d:?}");
}
