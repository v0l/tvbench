#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use dolby_vision::rpu::extension_metadata::blocks::ExtMetadataBlockLevel5;
use dolby_vision::rpu::generate::{GenerateConfig, GenerateProfile, VideoShot};
use dolby_vision::rpu::vdr_dm_data::CmVersion;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

fn probe_rpu(url: &str, timeout: Duration) -> Option<DoviParams> {
    let nal = lumina_video_core::stream_probe::probe(url, timeout).dolby_vision_rpu?;
    DoviParams::from_nal(&nal).ok()
}
use glass_bench_render::dovi::{DoviParams, dovi_sdr_pixel};
use glass_bench_render::{Gpu, SCENE_FORMAT};
use tv_core::colour::{ColourInfo, VideoRange};
use tv_core::dovi::DoviInfo;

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

fn rpu_nal(profile: GenerateProfile) -> Vec<u8> {
    let cfg = GenerateConfig {
        cm_version: CmVersion::V29,
        profile,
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
    cfg.generate_rpu_list()
        .unwrap()
        .remove(0)
        .write_hevc_unspec62_nalu()
        .unwrap()
}

fn nal_starts(stream: &[u8]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 < stream.len() {
        if stream[i] == 0 && stream[i + 1] == 0 && stream[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    starts
}

fn splice_rpu_after_every_picture(stream: &[u8], rpu: &[u8]) -> Vec<u8> {
    let starts = nal_starts(stream);
    let mut out = Vec::new();
    for (n, &s) in starts.iter().enumerate() {
        let mut end = starts.get(n + 1).map(|e| e - 3).unwrap_or(stream.len());
        while end > s && stream[end - 1] == 0 {
            end -= 1;
        }
        out.extend([0, 0, 0, 1]);
        out.extend(&stream[s..end]);
        if (stream[s] >> 1) & 0x3f < 32 {
            out.extend([0, 0, 0, 1]);
            out.extend(rpu);
        }
    }
    out
}

const LUMA10: u32 = 600;
const CB10: u32 = 500;
const CR10: u32 = 450;

fn make_stream(dir: &Path, profile: GenerateProfile) -> Option<PathBuf> {
    let base = dir.join("base.hevc");
    let vf = format!("format=yuv420p10le,geq=lum={LUMA10}:cb={CB10}:cr={CR10}");
    let ok = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=black:s=320x180:r=24"])
        .args(["-frames:v", "12", "-vf", &vf])
        .args(["-c:v", "libx265", "-x265-params"])
        .arg("log-level=error:repeat-headers=1:keyint=12:bframes=0:range=full")
        .arg(&base)
        .status()
        .ok()?
        .success();
    if !ok {
        return None;
    }
    let spliced = splice_rpu_after_every_picture(&std::fs::read(&base).ok()?, &rpu_nal(profile));
    let out = dir.join("dv.hevc");
    std::fs::write(&out, spliced).ok()?;
    Some(out)
}

#[test]
fn probe_rpu_reads_the_profile_from_a_generated_stream() {
    let Some(dir) = tempfile::tempdir().ok() else {
        return;
    };
    for (profile, want) in [
        (GenerateProfile::Profile5, 5),
        (GenerateProfile::Profile81, 8),
    ] {
        let Some(file) = make_stream(dir.path(), profile) else {
            return;
        };
        assert!(std::fs::metadata(&file).unwrap().len() < 100_000);
        let url = format!("file://{}", file.display());
        let got = probe_rpu(&url, Duration::from_secs(20)).expect("an RPU in the stream");
        assert_eq!(got.profile, want);
    }
}

#[test]
fn a_stream_without_an_rpu_gives_none() {
    let Some(dir) = tempfile::tempdir().ok() else {
        return;
    };
    let base = dir.path().join("base.hevc");
    let ok = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=gray:s=320x180:r=24"])
        .args([
            "-frames:v",
            "6",
            "-pix_fmt",
            "yuv420p10le",
            "-c:v",
            "libx265",
        ])
        .args(["-x265-params", "log-level=error"])
        .arg(&base)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let url = format!("file://{}", base.display());
    assert!(probe_rpu(&url, Duration::from_secs(20)).is_none());
}

fn draw_centre(gpu: &Gpu, p: &LuminaPlayer, w: u32, h: u32) -> [u8; 3] {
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
    let data = slice.get_mapped_range().unwrap();
    let i = (((h / 2) * w + w / 2) * 4) as usize;
    [data[i], data[i + 1], data[i + 2]]
}

fn wait(p: &mut LuminaPlayer, secs: u64, mut done: impl FnMut(&LuminaPlayer) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        for e in p.poll() {
            if let PlayerEvent::Failed(m) = e {
                panic!("player failed: {m}");
            }
        }
        if done(p) {
            return;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out");
}

fn played(gpu: &std::sync::Arc<Gpu>, file: &Path, colour: ColourInfo, expect_rpu: bool) -> [u8; 3] {
    lumina_video_core::audio_output::set_null_output(true);
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    p.set_colour(Some(colour));
    p.start(&format!("file://{}", file.display()), 0).unwrap();
    wait(&mut p, 40, |p| {
        p.has_frame() && (!expect_rpu || p.rpu_profile().is_some())
    });
    draw_centre(gpu, &p, 320, 180)
}

#[test]
fn the_player_maps_a_profile_5_stream_with_its_rpu_and_the_base_layer_differs() {
    let Some(gpu) = lavapipe_gpu() else {
        return;
    };
    let Some(dir) = tempfile::tempdir().ok() else {
        return;
    };
    let Some(file) = make_stream(dir.path(), GenerateProfile::Profile5) else {
        return;
    };
    let info = DoviInfo::from_jellyfin(Some(5), Some(6), Some(0)).unwrap();
    let mapped = played(
        &gpu,
        &file,
        ColourInfo::with_dovi(info, VideoRange::DolbyVision),
        true,
    );
    let unmapped = played(&gpu, &file, ColourInfo::new(VideoRange::Hdr10), false);

    let params: DoviParams = probe_rpu(
        &format!("file://{}", file.display()),
        Duration::from_secs(20),
    )
    .unwrap();
    let (y, cb, cr) = (
        (LUMA10 as f64 / 4.0).round() / 255.0,
        (CB10 as f64 / 4.0).round() / 255.0,
        (CR10 as f64 / 4.0).round() / 255.0,
    );
    let want = dovi_sdr_pixel(&params, y, cb, cr).map(|c| c * 255.0);
    eprintln!("mapped {mapped:?} unmapped {unmapped:?} cpu reference {want:?}");
    for c in 0..3 {
        assert!(
            (mapped[c] as f64 - want[c]).abs() <= 6.0,
            "channel {c}: mapped {mapped:?} reference {want:?}"
        );
    }
    let gap = (0..3)
        .map(|c| (mapped[c] as i32 - unmapped[c] as i32).abs())
        .max()
        .unwrap();
    assert!(gap >= 20, "mapped {mapped:?} unmapped {unmapped:?}");
}
