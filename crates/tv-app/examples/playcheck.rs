use std::time::{Duration, Instant};

use glass_bench_render::SCENE_FORMAT;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

fn main() {
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"))
        .try_init();
    let url = std::env::args().nth(1).expect("url");
    let secs: f64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(8.0);
    if let Some(device) = std::env::var("PLAYCHECK_SINK")
        .ok()
        .filter(|d| !d.is_empty())
    {
        lumina_video_core::audio_output::set_preferred_output(
            lumina_video_core::audio_output::find_output_id(&device),
        );
    } else if std::env::var_os("PLAYCHECK_REAL_AUDIO").is_none() {
        lumina_video_core::audio_output::set_null_output(true);
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu = std::sync::Arc::new(
        lumina_video_core::capabilities::open_gpu(
            &instance,
            None,
            &lumina_video_core::capabilities::GpuSelection {
                pci_bus: std::env::var("TVBENCH_GPU_BUS").ok(),
                masked: wgpu::Features::empty(),
            },
        )
        .map(|(adapter, device, queue)| glass_bench_render::Gpu {
            instance,
            adapter,
            device,
            queue,
        })
        .expect("gpu"),
    );
    println!("adapter {}", gpu.adapter_name());
    let hz: Option<f64> = std::env::var("PLAYCHECK_HZ")
        .ok()
        .and_then(|v| v.parse().ok());
    let target = hz.map(|_| {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 320,
                height: 180,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
    });
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    if let Some(hz) = hz
        && std::env::var_os("PLAYCHECK_NOCADENCE").is_none()
    {
        p.set_refresh_hz(hz as f32);
    }
    let started = Instant::now();
    let start_secs: u32 = std::env::args()
        .nth(3)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    p.start(&url, start_secs).unwrap();
    let mut first_frame = None;
    let mut synced = None;
    let mut last_pos = 0.0;
    let mut last_print = Instant::now();
    while started.elapsed().as_secs_f64() < secs {
        for e in p.poll() {
            match e {
                PlayerEvent::Position(t) => last_pos = t,
                PlayerEvent::Failed(m) => {
                    println!("FAILED {m}");
                    return;
                }
                PlayerEvent::Ended { .. } => println!("ended at {last_pos:.2}"),
                PlayerEvent::Tracks(t) => println!(
                    "tracks {}: {:?}",
                    t.len(),
                    t.iter().map(|t| (&t.kind, t.id)).collect::<Vec<_>>()
                ),
                PlayerEvent::Chapters(c) => println!("chapters {}", c.len()),
                PlayerEvent::Duration(d) => println!("duration {d:.2}"),
                _ => {}
            }
        }
        if first_frame.is_none() && p.has_frame() {
            first_frame = Some(started.elapsed());
        }
        if synced.is_none() && last_pos >= start_secs as f64 + 0.5 {
            synced = Some(started.elapsed());
        }
        if last_print.elapsed() > Duration::from_secs(1) {
            last_print = Instant::now();
            let r = p.reading();
            let c = p.counters();
            println!(
                "t={:.1} pos={last_pos:.2} frames={} fps={:?} dropped={:?} size={:?} queue={} decoder={:?} audio={:?} shown={:?}",
                started.elapsed().as_secs_f64(),
                c.frames_decoded,
                r.fps,
                r.dropped_frames,
                r.decoded_size,
                c.queue_depth,
                r.decoder.as_ref().map(|d| (&d.element, &d.reason)),
                r.audio_out.as_ref().map(|o| o.display()),
                r.shown,
            );
        }
        if let (Some(hz), Some(target)) = (hz, target.as_ref()) {
            let view = target.create_view(&Default::default());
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
                p.draw(&mut pass, 320.0, 180.0);
            }
            gpu.queue.submit([enc.finish()]);
            std::thread::sleep(Duration::from_secs_f64(1.0 / hz));
            continue;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    let r = p.reading();
    let c = p.counters();
    let cpu = std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|s| {
            let f: Vec<u64> = s
                .rsplit(')')
                .next()?
                .split_whitespace()
                .skip(11)
                .take(2)
                .filter_map(|v| v.parse().ok())
                .collect();
            Some((f.first()? + f.get(1)?) as f64 / 100.0)
        })
        .unwrap_or(0.0);
    let load = std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next().map(str::to_string))
        .unwrap_or_default();
    println!(
        "RESULT first_frame_ms={:?} synced_ms={:?} frames={} pos={last_pos:.2} fps={:?} dropped={:?} late={:?} shown={:?} decoder={:?} cpu_pct={:.0} load={load} pull_ms={:.2} upload_ms={:.2} depth={}",
        first_frame.map(|d| d.as_millis()),
        synced.map(|d| d.as_millis()),
        c.frames_decoded,
        r.fps,
        r.dropped_frames,
        r.late_frames,
        r.shown,
        r.decoder.as_ref().map(|d| d.element.clone()),
        cpu / started.elapsed().as_secs_f64() * 100.0,
        c.pull_ms,
        c.upload_ms,
        c.queue_depth,
    );
    if let Some(d) = r.decoder {
        if let Some(why) = d.reason {
            println!("why software: {why}");
        }
        for (i, a) in d.attempts.iter().enumerate() {
            println!(
                "attempt {}: {} {}: {}",
                i + 1,
                a.decoder,
                a.device,
                a.result
            );
        }
    }
    p.stop();
}
