#![cfg(target_os = "linux")]

use std::process::Command;
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

fn lavapipe_gpu() -> Option<std::sync::Arc<Gpu>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu = Gpu::with_instance(instance, None).ok()?;
    gpu.adapter_name()
        .to_lowercase()
        .contains("llvmpipe")
        .then(|| std::sync::Arc::new(gpu))
}

fn mid_gop_ts() -> Option<std::path::PathBuf> {
    let dir = std::env::temp_dir();
    let full = dir.join(format!("tvb-join-{}-full.ts", std::process::id()));
    let status = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=25:duration=14",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=14"])
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ])
        .args(["-g", "150", "-keyint_min", "150", "-sc_threshold", "0"])
        .args(["-c:a", "mp2", "-f", "mpegts"])
        .arg(&full)
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    let bytes = std::fs::read(&full).ok()?;
    let _ = std::fs::remove_file(&full);
    let cut = (bytes.len() / 188 / 5) * 188;
    let joined = dir.join(format!("tvb-join-{}-mid.ts", std::process::id()));
    std::fs::write(&joined, &bytes[cut..]).ok()?;
    Some(joined)
}

#[test]
fn a_join_in_the_middle_of_a_gop_is_not_blamed_on_the_hardware_decoder() {
    let Some(gpu) = lavapipe_gpu() else {
        eprintln!("skipped: no llvmpipe adapter");
        return;
    };
    let Some(file) = mid_gop_ts() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    p.start(&format!("file://{}", file.display()), 0).unwrap();
    let deadline = Instant::now() + Duration::from_secs(40);
    let mut shown = false;
    while Instant::now() < deadline && !shown {
        for e in p.poll() {
            match e {
                PlayerEvent::Failed(m) => panic!("player failed: {m}"),
                PlayerEvent::Position(_) => shown = true,
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    let reading = p.reading();
    p.stop();
    let _ = std::fs::remove_file(file);
    assert!(shown, "no picture after a join in the middle of a GOP");
    let pick = reading.decoder.expect("a decoder is reported");
    let why = pick.reason.unwrap_or_default();
    assert!(
        pick.hardware || !why.contains("no frame after"),
        "{} {why}",
        pick.element
    );
}
