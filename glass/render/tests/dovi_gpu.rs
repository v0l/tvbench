use dolby_vision::rpu::dovi_rpu::DoviRpu;
use dolby_vision::rpu::extension_metadata::blocks::ExtMetadataBlockLevel5;
use dolby_vision::rpu::generate::{GenerateConfig, GenerateProfile, VideoShot};
use dolby_vision::rpu::vdr_dm_data::CmVersion;
use glass_bench_render::dovi::*;
use glass_bench_render::tonemap::{quantise, srgb_oetf};
use wgpu::util::DeviceExt;

const W: u32 = 320;
const H: u32 = 180;
const BAR: u32 = 40;

fn profile5() -> DoviParams {
    profile5_with_peak(203.0)
}

fn profile5_with_peak(peak: f64) -> DoviParams {
    let cfg = GenerateConfig {
        cm_version: CmVersion::V29,
        profile: GenerateProfile::Profile5,
        long_play_mode: false,
        length: 1,
        source_min_pq: None,
        source_max_pq: None,
        l1_avg_pq_cm_version: None,
        level5: ExtMetadataBlockLevel5::default(),
        level6: None,
        level254: None,
        default_metadata_blocks: vec![],
        shots: vec![VideoShot {
            duration: 1,
            ..Default::default()
        }],
    };
    let rpu: DoviRpu = cfg.generate_rpu_list().unwrap().remove(0);
    let mut p = DoviParams::from_nal(&rpu.write_hevc_unspec62_nalu().unwrap()).unwrap();
    p.source_max_nits = peak;
    p
}

const BARS: [[f64; 3]; 8] = [
    [203.0, 203.0, 203.0],
    [180.0, 160.0, 20.0],
    [20.0, 170.0, 170.0],
    [20.0, 180.0, 20.0],
    [170.0, 20.0, 170.0],
    [190.0, 20.0, 20.0],
    [20.0, 20.0, 190.0],
    [30.0, 30.0, 30.0],
];

struct Frame {
    y: Vec<u8>,
    uv: Vec<u8>,
}

fn bar_codes(p: &DoviParams) -> Vec<[u8; 3]> {
    BARS.iter()
        .map(|rgb| {
            let c = dovi_encode(p, *rgb);
            c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        })
        .collect()
}

fn frame(p: &DoviParams) -> Frame {
    let codes = bar_codes(p);
    let mut y = vec![0u8; (W * H) as usize];
    for row in 0..H {
        for x in 0..W {
            y[(row * W + x) as usize] = codes[(x / BAR) as usize][0];
        }
    }
    let mut uv = Vec::new();
    for _ in 0..H / 2 {
        for x in 0..W / 2 {
            let c = codes[(x * 2 / BAR) as usize];
            uv.push(c[1]);
            uv.push(c[2]);
        }
    }
    Frame { y, uv }
}

fn interior(x: u32) -> bool {
    let m = x % BAR;
    (6..BAR - 6).contains(&m)
}

fn upload(
    g: &glass_bench_render::Gpu,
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

fn render_sdr(g: &glass_bench_render::Gpu, f: &Frame, p: &DoviParams) -> Vec<u8> {
    let luma = upload(g, W, H, wgpu::TextureFormat::R8Unorm, &f.y);
    let chroma = upload(g, W / 2, H / 2, wgpu::TextureFormat::Rg8Unorm, &f.uv);
    let target = g.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: W,
            height: H,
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
    let bpr = (W * 4).div_ceil(256) * 256;
    let buffer = g.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bpr * H) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mapper = DoviMapper::new(&g.device, wgpu::TextureFormat::Rgba8Unorm);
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
        mapper.draw_sdr(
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
                rows_per_image: Some(H),
            },
        },
        wgpu::Extent3d {
            width: W,
            height: H,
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
    for row in 0..H {
        let s = (row * bpr) as usize;
        out.extend_from_slice(&data[s..s + (W * 4) as usize]);
    }
    out
}

fn naive_rgba(f: &Frame) -> Vec<u8> {
    let mut out = Vec::new();
    for row in 0..H {
        for x in 0..W {
            let y = f.y[(row * W + x) as usize] as f64 / 255.0;
            let ci = ((row / 2) * (W / 2) + x / 2) as usize * 2;
            let cb = f.uv[ci] as f64 / 255.0 - 128.0 / 255.0;
            let cr = f.uv[ci + 1] as f64 / 255.0 - 128.0 / 255.0;
            let r = y + 1.5748 * cr;
            let g = y - 0.1873 * cb - 0.4681 * cr;
            let b = y + 1.8556 * cb;
            for c in [r, g, b] {
                out.push(quantise(c.clamp(0.0, 1.0)));
            }
            out.push(255);
        }
    }
    out
}

fn expected_bar(p: &DoviParams, bar: usize) -> [f64; 3] {
    let codes = bar_codes(p)[bar];
    dovi_sdr_pixel(
        p,
        codes[0] as f64 / 255.0,
        codes[1] as f64 / 255.0,
        codes[2] as f64 / 255.0,
    )
}

#[test]
fn profile_5_gpu_matches_the_cpu_reference_and_shows_the_intended_colours() {
    let p = profile5();
    let f = frame(&p);
    let g = glass_bench_render::Gpu::headless().unwrap();
    let after = render_sdr(&g, &f, &p);
    let mut worst = 0.0f64;
    for row in 8..H - 8 {
        for x in (0..W).filter(|x| interior(*x)) {
            let want = expected_bar(&p, (x / BAR) as usize);
            for c in 0..3 {
                let got = after[((row * W + x) * 4) as usize + c] as f64;
                worst = worst.max((got - want[c] * 255.0).abs());
            }
        }
    }
    eprintln!("worst gpu vs cpu error in 8 bit codes: {worst:.3}");
    assert!(worst <= 1.5, "worst {worst}");

    let intended = |bar: usize| {
        let rgb = BARS[bar];
        let sdr = [
            1.6605 * rgb[0] - 0.5876 * rgb[1] - 0.0728 * rgb[2],
            -0.1246 * rgb[0] + 1.1329 * rgb[1] - 0.0083 * rgb[2],
            -0.0182 * rgb[0] - 0.1006 * rgb[1] + 1.1187 * rgb[2],
        ];
        sdr.map(|c| srgb_oetf::<f64>((c / 203.0).clamp(0.0, 1.0)) * 255.0)
    };
    let before = naive_rgba(&f);
    let at = |img: &[u8], bar: usize| {
        let i = ((90 * W + bar as u32 * BAR + 20) * 4) as usize;
        [img[i] as f64, img[i + 1] as f64, img[i + 2] as f64]
    };
    let mut worst_after = 0.0f64;
    let mut best_before = f64::MAX;
    for bar in 0..8 {
        let want = intended(bar);
        let a = at(&after, bar);
        let b = at(&before, bar);
        let err = |v: [f64; 3]| (0..3).map(|c| (v[c] - want[c]).abs()).fold(0.0, f64::max);
        worst_after = worst_after.max(err(a));
        if bar != 7 {
            best_before = best_before.min(err(b));
        }
    }
    eprintln!("intended colour error after {worst_after:.1}, smallest before {best_before:.1}");
    assert!(worst_after <= 6.0, "mapped colours off by {worst_after}");
    assert!(
        best_before > 40.0,
        "without the RPU every coloured bar is wrong, smallest error {best_before}"
    );

    let mut both = Vec::new();
    for row in 0..H as usize {
        let s = row * W as usize * 4;
        both.extend_from_slice(&before[s..s + W as usize * 4]);
        both.extend_from_slice(&after[s..s + W as usize * 4]);
    }
    let stills = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/media/dolby-vision-p5-before-after.png");
    if std::env::var("GLASS_BENCH_BLESS").is_ok() || !stills.exists() {
        glass_bench_render::image_out::write_png(&stills, W * 2, H, &both).unwrap();
    }
    let (gw, gh, want) = glass_bench_render::image_out::read_png(&stills).unwrap();
    assert_eq!((gw, gh), (W * 2, H));
    let d = glass_bench_render::image_out::diff(&both, &want, 1);
    assert!(d.bad_fraction <= 0.0005, "{d:?}");
}

#[test]
fn profile_5_hdr_path_scales_to_the_display_peak() {
    let p = profile5_with_peak(900.0);
    let bright = dovi_hdr_linear(&p, 0.7, 0.5, 0.5, 1000.0);
    let capped = dovi_hdr_linear(&p, 0.7, 0.5, 0.5, 300.0);
    eprintln!("bright {bright:?} capped {capped:?}");
    assert!(bright[1] >= capped[1]);
    let luma = |c: [f64; 3]| (0.2627 * c[0] + 0.6780 * c[1] + 0.0593 * c[2]) * 203.0;
    assert!(luma(capped) <= 300.5, "{}", luma(capped));
    assert!(luma(bright) > luma(capped));
}
