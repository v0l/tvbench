#![cfg(target_os = "linux")]

use std::process::Command;
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::player_api::{Aspect, PlayerEvent};
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

#[path = "common/wakeup.rs"]
mod wakeup;

fn lavapipe_gpu() -> Option<std::sync::Arc<Gpu>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu = lumina_video_core::capabilities::open_gpu(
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
    .ok()?;
    gpu.adapter_name()
        .to_lowercase()
        .contains("llvmpipe")
        .then(|| std::sync::Arc::new(gpu))
}

fn rich_video() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let dir = tempfile::Builder::new()
        .prefix("tvb-lumina-")
        .tempdir()
        .ok()?
        .keep();
    let srt = dir.join("en.srt");
    let srt2 = dir.join("fr.srt");
    std::fs::write(&srt, "1\n00:00:00,500 --> 00:00:05,500\nHello there\n").ok()?;
    std::fs::write(&srt2, "1\n00:00:00,500 --> 00:00:05,500\nBonjour\n").ok()?;
    let meta = dir.join("meta.txt");
    std::fs::write(
        &meta,
        ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=4000\ntitle=One\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=4000\nEND=8000\ntitle=Two\n",
    )
    .ok()?;
    let out = dir.join("t.mkv");
    let ok = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=0x00ff00:s=320x240:r=25:d=8"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=8"])
        .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=8"])
        .arg("-i")
        .arg(&srt)
        .arg("-i")
        .arg(&srt2)
        .arg("-i")
        .arg(&meta)
        .args([
            "-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:s", "-map", "4:s",
        ])
        .args(["-map_metadata", "5", "-map_chapters", "5"])
        .args([
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-c:s", "srt",
        ])
        .args([
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:1",
            "language=jpn",
        ])
        .args([
            "-metadata:s:s:0",
            "language=eng",
            "-metadata:s:s:1",
            "language=fra",
        ])
        .arg(&out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    ok.then_some((dir, out))
}

fn pump(
    p: &mut LuminaPlayer,
    mut done: impl FnMut(&[PlayerEvent], &LuminaPlayer) -> bool,
) -> Vec<PlayerEvent> {
    let mut all = Vec::new();
    tv_wait::until("the player events", || {
        all.extend(p.poll());
        done(&all, p)
    });
    all
}

#[test]
fn lumina_player_plays_a_real_file_and_reports_tracks_and_chapters() {
    let Some(gpu) = lavapipe_gpu() else {
        eprintln!("no lavapipe, skipping");
        return;
    };
    let Some((dir, video)) = rich_video() else {
        eprintln!("ffmpeg missing, skipping");
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    let layer = p.layer();
    assert!(!glass_bench_render::VideoLayer::active(&layer));
    p.start(&format!("file://{}", video.display()), 0).unwrap();
    assert!(p.is_running());

    let ev = pump(&mut p, |ev, p| {
        p.has_frame()
            && ev.iter().any(|e| matches!(e, PlayerEvent::Tracks(t) if t.iter().filter(|x| x.kind == "audio").count() == 2))
            && ev.iter().any(|e| matches!(e, PlayerEvent::Chapters(c) if c.len() == 2))
            && ev.iter().any(|e| matches!(e, PlayerEvent::Position(t) if *t > 0.4))
            && ev.iter().any(|e| matches!(e, PlayerEvent::Duration(_)))
    });
    assert!(
        ev.iter()
            .any(|e| matches!(e, PlayerEvent::Duration(d) if (*d - 8.0).abs() < 0.3))
    );
    assert_eq!(p.frame_size(), Some((320, 240)));
    assert!(glass_bench_render::VideoLayer::active(&layer));

    p.set_subtitle(Some(1));
    let mut text = None;
    pump(&mut p, |_, p| {
        text = p.embedded_subtitle(1.5);
        text.is_some()
    });
    assert_eq!(text.as_deref(), Some("Bonjour"));

    p.toggle_pause();
    let ev = pump(&mut p, |ev, _| {
        ev.iter().any(|e| matches!(e, PlayerEvent::Paused(true)))
    });
    assert!(ev.iter().any(|e| matches!(e, PlayerEvent::Paused(true))));
    p.toggle_pause();
    pump(&mut p, |ev, _| {
        ev.iter().any(|e| matches!(e, PlayerEvent::Paused(false)))
    });

    p.seek_to(6.0);
    pump(&mut p, |ev, _| {
        ev.iter()
            .any(|e| matches!(e, PlayerEvent::Position(t) if *t >= 5.5))
    });
    p.set_aspect(Aspect::Fill);
    p.set_volume(40);
    p.set_muted(true);
    p.stop();
    assert!(!p.is_running());
    assert!(!glass_bench_render::VideoLayer::active(&layer));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_restart_right_after_a_stop_still_plays_and_the_main_thread_never_waits_for_the_close() {
    let Some(gpu) = lavapipe_gpu() else {
        return;
    };
    let Some((dir, video)) = rich_video() else {
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    let url = format!("file://{}", video.display());
    let cold = Instant::now();
    p.start(&url, 0).unwrap();
    let cold_start = cold.elapsed();
    pump(&mut p, |ev, _| {
        ev.iter().any(|e| matches!(e, PlayerEvent::Position(_)))
    });
    let sampler = wakeup::WakeupSampler::start(Duration::from_millis(1));
    let spawn_cost = (0..5)
        .map(|_| {
            let t = Instant::now();
            std::thread::spawn(|| {}).join().unwrap();
            t.elapsed()
        })
        .max()
        .unwrap();
    let mut worst = Duration::ZERO;
    for _ in 0..5 {
        let before = tv_app::thread_clock::mark();
        p.start(&url, 0).unwrap();
        let span = tv_app::thread_clock::Span::between(&before, &tv_app::thread_clock::mark());
        worst = worst.max(Duration::from_secs_f64(
            ((span.wall_ms - span.runq_ms) / 1000.0).max(0.0),
        ));
        assert!(p.is_running());
    }
    let lateness = sampler.finish();
    println!(
        "worst start call {worst:?} cold {cold_start:?} {}",
        lateness.max_ms
    );
    let bound = cold_start
        + spawn_cost
        + Duration::from_secs_f32((lateness.max_ms + lateness.p50_ms) / 1000.0);
    assert!(worst <= bound, "{worst:?} against {bound:?}");
    pump(&mut p, |ev, _| {
        ev.iter().any(|e| matches!(e, PlayerEvent::Position(_)))
    });
    p.stop();
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn lumina_player_resumes_from_a_start_offset() {
    let Some(gpu) = lavapipe_gpu() else {
        return;
    };
    let Some((dir, video)) = rich_video() else {
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    p.start(&format!("file://{}", video.display()), 5).unwrap();
    let ev = pump(&mut p, |ev, _| {
        ev.iter()
            .any(|e| matches!(e, PlayerEvent::Position(t) if *t >= 4.5))
    });
    let first = ev
        .iter()
        .find_map(|e| {
            if let PlayerEvent::Position(t) = e {
                Some(*t)
            } else {
                None
            }
        })
        .unwrap();
    assert!(first >= 4.0, "first reported position was {first}");
    std::fs::remove_dir_all(dir).ok();
}

fn resumed_fixture(video: &std::path::Path) -> bool {
    Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=25:duration=20",
        ])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=20",
        ])
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-g",
            "50",
            "-keyint_min",
            "50",
            "-sc_threshold",
            "0",
            "-c:a",
            "ac3",
            "-b:a",
            "192k",
            "-ac",
            "2",
            "-shortest",
        ])
        .arg(video)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn a_resumed_25_fps_mkv_shows_frames_at_the_resume_point_within_two_seconds() {
    let Some(gpu) = lavapipe_gpu() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("tvb-resume-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("resume.mkv");
    if !resumed_fixture(&video) {
        return;
    }
    lumina_video_core::audio_output::set_null_output(true);
    let time_to_sync = |from: u32| {
        let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
        let started = Instant::now();
        p.start(&format!("file://{}", video.display()), from)
            .unwrap();
        pump(&mut p, |ev, p| {
            p.has_frame()
                && ev
                    .iter()
                    .any(|e| matches!(e, PlayerEvent::Position(t) if *t >= f64::from(from) + 0.5))
        });
        let taken = started.elapsed();
        p.stop();
        taken
    };
    let from_the_start = time_to_sync(0);
    let to_sync = time_to_sync(10);
    let one_gop = Duration::from_millis(40) * 25;
    let bound = from_the_start + one_gop;
    assert!(
        to_sync <= bound,
        "first synced frame after {to_sync:?}, bound {bound:?}"
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_resumed_mkv_on_the_real_sink_path_is_in_sync_within_two_seconds() {
    let Some(gpu) = lavapipe_gpu() else {
        return;
    };
    let node = format!("tvb-resume-{}", std::process::id());
    let Ok(mut sink) = Command::new("pw-loopback")
        .args(["-n", &node])
        .arg(format!(
            "--capture-props=media.class=Audio/Sink node.name={node} audio.position=[FL FR]"
        ))
        .arg(format!(
            "--playback-props=node.name={node}-out node.passive=true target.object=Dummy-Driver"
        ))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return;
    };
    std::thread::sleep(Duration::from_millis(1500));
    let dir = std::env::temp_dir().join(format!("tvb-resume-real-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("resume.mkv");
    let ready = resumed_fixture(&video);
    let mut to_sync = None;
    if ready {
        lumina_video_core::audio_output::set_null_output(false);
        lumina_video_core::audio_output::set_preferred_output(
            lumina_video_core::audio_output::find_output_id(&node),
        );
        let time_to_sync = |from: u32| {
            let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
            let started = Instant::now();
            p.start(&format!("file://{}", video.display()), from)
                .unwrap();
            pump(&mut p, |ev, p| {
                p.has_frame()
                    && ev.iter().any(
                        |e| matches!(e, PlayerEvent::Position(t) if *t >= f64::from(from) + 0.5),
                    )
            });
            let taken = started.elapsed();
            p.stop();
            taken
        };
        let from_the_start = time_to_sync(0);
        to_sync = Some((from_the_start, time_to_sync(10)));
    }
    sink.kill().ok();
    sink.wait().ok();
    std::fs::remove_dir_all(dir).ok();
    if let Some((from_the_start, to_sync)) = to_sync {
        let one_gop = Duration::from_millis(40) * 25;
        assert!(
            to_sync <= from_the_start + one_gop,
            "synced after {to_sync:?} on the real sink path, {from_the_start:?} from the start"
        );
    }
}

fn draw_to_pixels(gpu: &Gpu, p: &LuminaPlayer, w: u32, h: u32) -> Vec<u8> {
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
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (w * h * 4) as u64,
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
                bytes_per_row: Some(w * 4),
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
    slice.get_mapped_range().unwrap().to_vec()
}

fn px(data: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [data[i], data[i + 1], data[i + 2], data[i + 3]]
}

#[test]
fn decoded_frames_draw_on_the_renderers_own_device_with_aspect_modes() {
    let Some(gpu) = lavapipe_gpu() else {
        return;
    };
    let Some((dir, video)) = rich_video() else {
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    p.start(&format!("file://{}", video.display()), 0).unwrap();
    pump(&mut p, |_, p| p.has_frame());

    let (w, h) = (640u32, 360u32);
    let fit = draw_to_pixels(&gpu, &p, w, h);
    let green = px(&fit, w, w / 2, h / 2);
    assert!(
        green[1] > 200 && green[0] < 60 && green[2] < 60,
        "centre {green:?}"
    );
    let bar = px(&fit, w, 5, h / 2);
    assert_eq!(
        &bar[..3],
        &[0, 0, 0],
        "4:3 video must be pillarboxed, got {bar:?}"
    );

    p.set_aspect(Aspect::Fill);
    let fill = draw_to_pixels(&gpu, &p, w, h);
    let edge = px(&fill, w, 5, h / 2);
    assert!(edge[1] > 200, "fill must cover the edge, got {edge:?}");

    p.set_aspect(Aspect::Stretch);
    let stretch = draw_to_pixels(&gpu, &p, w, h);
    let edge = px(&stretch, w, 5, h / 2);
    assert!(edge[1] > 200, "stretch must cover the edge, got {edge:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_software_decoded_hdr10_file_keeps_ten_bit_frames_and_its_colour() {
    let Some(gpu) = lavapipe_gpu() else {
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    lumina_video_core::decode_open::force_software(true);
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    let path = format!("{}/tests/data/hdr10.mp4", env!("CARGO_MANIFEST_DIR"));
    p.start(&format!("file://{path}"), 0).unwrap();
    pump(&mut p, |_, p| p.has_frame() && p.colour().is_some());
    lumina_video_core::decode_open::force_software(false);
    let colour = p.colour().unwrap();
    assert_eq!(colour.range, tv_core::colour::VideoRange::Hdr10);
    let format = p.frame_format().unwrap();
    assert!(
        matches!(
            format,
            lumina_video_core::video::PixelFormat::Yuv420p10
                | lumina_video_core::video::PixelFormat::P010
        ),
        "{format:?}"
    );
}

#[test]
fn a_gpu_without_sixteen_bit_textures_plays_a_ten_bit_file_without_validation_errors() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let Ok(gpu) = lumina_video_core::capabilities::open_gpu(
        &instance,
        None,
        &lumina_video_core::capabilities::GpuSelection {
            pci_bus: std::env::var("TVBENCH_GPU_BUS").ok(),
            masked: wgpu::Features::TEXTURE_FORMAT_16BIT_NORM,
        },
    )
    .map(|(adapter, device, queue)| glass_bench_render::Gpu {
        instance,
        adapter,
        device,
        queue,
    }) else {
        return;
    };
    if !gpu.adapter_name().to_lowercase().contains("llvmpipe") {
        return;
    }
    assert!(
        !gpu.device
            .features()
            .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
    );
    let gpu = std::sync::Arc::new(gpu);
    lumina_video_core::audio_output::set_null_output(true);
    lumina_video_core::decode_open::force_software(true);
    let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    let path = format!("{}/tests/data/hdr10.mp4", env!("CARGO_MANIFEST_DIR"));
    p.start(&format!("file://{path}"), 0).unwrap();
    pump(&mut p, |_, p| p.has_frame() && p.colour().is_some());
    lumina_video_core::decode_open::force_software(false);
    let error = pollster::block_on(scope.pop());
    assert!(error.is_none(), "{error:?}");
}

#[test]
fn a_gpu_validation_error_ends_the_playback_with_a_shown_failure() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let Ok(gpu) = lumina_video_core::capabilities::open_gpu(
        &instance,
        None,
        &lumina_video_core::capabilities::GpuSelection {
            pci_bus: std::env::var("TVBENCH_GPU_BUS").ok(),
            masked: wgpu::Features::TEXTURE_FORMAT_16BIT_NORM,
        },
    )
    .map(|(adapter, device, queue)| glass_bench_render::Gpu {
        instance,
        adapter,
        device,
        queue,
    }) else {
        return;
    };
    if !gpu.adapter_name().to_lowercase().contains("llvmpipe") {
        return;
    }
    tv_app::diag::install_gpu_handlers(&gpu.device, None);
    let gpu = std::sync::Arc::new(gpu);
    lumina_video_core::audio_output::set_null_output(true);
    lumina_video_core::decode_open::force_software(true);
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    let path = format!("{}/tests/data/hdr10.mp4", env!("CARGO_MANIFEST_DIR"));
    p.start(&format!("file://{path}"), 0).unwrap();
    pump(&mut p, |_, p| p.has_frame());
    lumina_video_core::decode_open::force_software(false);
    let _rejected = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("injected"),
        size: wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R16Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let events = pump(&mut p, |ev, _| {
        ev.iter().any(|e| matches!(e, PlayerEvent::Failed(_)))
    });
    let failure = events
        .iter()
        .find_map(|e| match e {
            PlayerEvent::Failed(m) => Some(m.clone()),
            _ => None,
        })
        .unwrap();
    assert!(failure.contains("graphics driver"), "{failure}");
    assert!(!p.is_running());
}

#[test]
fn a_hardware_decoded_hdr10_file_reads_hardware_and_keeps_ten_bit_frames() {
    let Some(gpu) = lavapipe_gpu() else {
        return;
    };
    if lumina_video_core::decode_open::devices().is_empty() {
        return;
    }
    lumina_video_core::audio_output::set_null_output(true);
    lumina_video_core::decode_open::force_hardware();
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    let path = format!("{}/tests/data/hdr10.mp4", env!("CARGO_MANIFEST_DIR"));
    p.start(&format!("file://{path}"), 0).unwrap();
    pump(&mut p, |_, p| p.has_frame() && p.colour().is_some());
    lumina_video_core::decode_open::force_software(false);
    let pick = p.reading().decoder.expect("decoder row");
    if !pick.hardware && !pick.attempts.is_empty() && pick.attempts.iter().all(|a| !a.ok) {
        eprintln!("skipped, every hardware decoder refused: {pick:?}");
        return;
    }
    assert!(pick.hardware, "{pick:?}");
    assert_eq!(
        p.frame_format(),
        Some(lumina_video_core::video::PixelFormat::P010)
    );
}

#[test]
fn a_missing_file_is_reported_as_a_failure() {
    let Some(gpu) = lavapipe_gpu() else {
        return;
    };
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    p.start("file:///nonexistent/video.mkv", 0).unwrap();
    pump(&mut p, |ev, _| {
        ev.iter().any(|e| matches!(e, PlayerEvent::Failed(_)))
    });
    assert!(!p.is_running());
}
