use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::deinterlace::policy::{Mode, Quality, Settings};
use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

fn gpu() -> Arc<Gpu> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let want = std::env::var("PROOF_ADAPTER").unwrap_or_else(|_| "llvmpipe".into());
    let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN))
        .into_iter()
        .find(|a| {
            let i = a.get_info();
            i.device_pci_bus_id == want
                || (!want.contains(':') && i.name.to_lowercase().contains(&want.to_lowercase()))
        })
        .unwrap_or_else(|| panic!("no adapter matches {want}"));
    eprintln!("adapter: {}", adapter.get_info().name);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("deint_proof"),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .expect("device");
    Arc::new(Gpu {
        instance,
        adapter,
        device,
        queue,
    })
}

fn draw(gpu: &Gpu, p: &LuminaPlayer, w: u32, h: u32) -> Vec<u8> {
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SCENE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let bpr = (w * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bpr * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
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
        p.draw(&mut pass, w as f32, h as f32);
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
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([enc.finish()]);
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range().unwrap();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let start = (y * bpr) as usize;
        out.extend_from_slice(&data[start..start + (w * 4) as usize]);
    }
    out
}

fn comb(rgba: &[u8], w: u32, h: u32) -> f64 {
    let luma = |x: usize, y: usize| {
        let i = (y * w as usize + x) * 4;
        0.299 * rgba[i] as f64 + 0.587 * rgba[i + 1] as f64 + 0.114 * rgba[i + 2] as f64
    };
    let mut sum = 0.0;
    let mut n = 0u64;
    for y in 1..h as usize - 1 {
        for x in (0..w as usize).step_by(2) {
            let c = luma(x, y);
            let up = luma(x, y - 1);
            let dn = luma(x, y + 1);
            let d = (c - up) * (c - dn);
            if d > 0.0 {
                sum += d.sqrt();
            }
            n += 1;
        }
    }
    sum / n as f64
}

fn save(path: &PathBuf, rgba: &[u8], w: u32, h: u32, crop: Option<(u32, u32, u32, u32)>) {
    let (cx, cy, cw, ch) = crop.unwrap_or((0, 0, w, h));
    let mut img = image::RgbaImage::new(cw, ch);
    for y in 0..ch {
        for x in 0..cw {
            let i = (((cy + y) * w + cx + x) * 4) as usize;
            img.put_pixel(x, y, image::Rgba([rgba[i], rgba[i + 1], rgba[i + 2], 255]));
        }
    }
    img.save(path).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let file = &args[1];
    let out_dir = PathBuf::from(&args[2]);
    let tag = &args[3];
    let mode = match args.get(4).map(String::as_str) {
        Some("off") => Mode::Off,
        Some("always") => Mode::Always,
        _ => Mode::Auto,
    };
    let quality = match args.get(5).map(String::as_str) {
        Some("bob") => Quality::Bob,
        Some("adaptive") => Quality::MotionAdaptive,
        _ => Quality::Automatic,
    };
    let secs: u64 = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(14);
    std::fs::create_dir_all(&out_dir).unwrap();
    lumina_video_core::audio_output::set_null_output(true);
    let gpu = gpu();
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    p.set_deinterlace(Settings { mode, quality });
    p.start(&format!("file://{file}"), 0).unwrap();
    let (w, h) = (1920u32, 1080u32);
    let started = Instant::now();
    let deadline = started + Duration::from_secs(secs);
    let mut shots = 0;
    let mut next_shot = started + Duration::from_secs(6);
    let mut positions = 0u64;
    let mut polls = 0u64;
    let mut info_printed = false;
    while Instant::now() < deadline {
        for e in p.poll() {
            match e {
                PlayerEvent::Failed(m) => panic!("player failed: {m}"),
                PlayerEvent::Position(_) => positions += 1,
                _ => {}
            }
        }
        polls += 1;
        if Instant::now() >= next_shot && p.has_frame() {
            let rgba = draw(&gpu, &p, w, h);
            let path = out_dir.join(format!("{tag}_{shots}.png"));
            save(&path, &rgba, w, h, None);
            let crop = out_dir.join(format!("{tag}_{shots}_crop.png"));
            save(
                &crop,
                &rgba,
                w,
                h,
                Some((w / 2 - 240, h / 2 - 135, 480, 270)),
            );
            println!(
                "{tag} shot {shots}: comb energy {:.3} ({} x {}) {}",
                comb(&rgba, w, h),
                w,
                h,
                path.display()
            );
            if !info_printed {
                let r = p.reading();
                println!(
                    "{tag} reading: scan {:?} deinterlaced {:?} facts {:?} fps {:?}",
                    r.scan, r.deinterlaced, r.facts, r.fps
                );
                info_printed = true;
            }
            shots += 1;
            next_shot += Duration::from_millis(700);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let r = p.reading();
    let secs = started.elapsed().as_secs_f64();
    println!(
        "{tag} done: {polls} polls, {positions} position events in {secs:.1}s, stats {:?}, reading scan {:?} deinterlaced {:?} fps {:?}",
        p.stats(),
        r.scan,
        r.deinterlaced,
        r.fps
    );
    p.stop();
}
