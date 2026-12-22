#![cfg(all(target_os = "linux", feature = "desktop"))]

use std::process::Command;
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::decode_attempts::{
    Attempts, DecodeCandidate, DecodeDevice, DecodeOptions, FailureKind, FailureMemory, StreamNeed,
    classify,
};
use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

fn clip() -> Option<std::path::PathBuf> {
    let path = std::env::temp_dir().join(format!("tvb-uhd-{}.mkv", std::process::id()));
    let ok = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", "testsrc2=s=3840x1604:r=24:d=2"])
        .args([
            "-c:v",
            "libx265",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
        ])
        .args(["-x265-params", "log-level=error"])
        .arg(&path)
        .status()
        .ok()?
        .success();
    ok.then_some(path)
}

fn software_gpu() -> Option<std::sync::Arc<Gpu>> {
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

#[test]
fn a_missing_first_device_falls_through_to_the_visible_gpu_for_a_4k_hevc_clip() {
    if std::env::var_os("TVBENCH_REAL_DECODE").is_none() {
        eprintln!("set TVBENCH_REAL_DECODE=1 and run under gpu-run 1 to use the real decoder");
        return;
    }
    assert_eq!(
        std::env::var("CUDA_VISIBLE_DEVICES").as_deref(),
        Ok("1"),
        "run this only through gpu-run 1"
    );
    let Some(gpu) = software_gpu() else {
        eprintln!("no software renderer, set VK_ICD_FILENAMES to lvp_icd.json");
        return;
    };
    let Some(file) = clip() else {
        eprintln!("ffmpeg with libx265 is not available");
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    let need = StreamNeed {
        codec: "hevc".into(),
        profile: Some("Main".into()),
        bit_depth: 8,
        width: 3840,
        height: 1604,
        level: Some(5.1),
    };
    let mut player = LuminaPlayer::new(gpu, SCENE_FORMAT);
    let mut options: DecodeOptions = player.decode_options(&need);
    eprintln!("devices {:?}", options.devices);
    eprintln!(
        "candidates {:?}",
        options
            .candidates
            .iter()
            .map(|c| c.name())
            .collect::<Vec<_>>()
    );
    options.candidates.push(DecodeCandidate::hardware(
        "hwmedia nvidia",
        Some(DecodeDevice {
            key: "cuda:7".into(),
            label: "GPU 7".into(),
        }),
        1000,
    ));
    options
        .devices
        .push(lumina_video_core::decode_attempts::DeviceReport {
            key: "cuda:7".into(),
            free_bytes: Some(u64::MAX),
            total_bytes: None,
        });
    let mut memory = FailureMemory::new();
    let mut attempts = Attempts::plan(need, options, &mut memory);
    let url = format!("file://{}", file.display());
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut played = false;
    while !played && Instant::now() < deadline {
        let Some(candidate) = attempts.advance() else {
            break;
        };
        if let Err(e) = player.pin_decoder(Some(&candidate)) {
            attempts.fail(classify(&e), &e, &mut memory);
            continue;
        }
        player.start(&url, 0).unwrap();
        let attempt_end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < attempt_end {
            let mut failed = None;
            for e in player.poll() {
                match e {
                    PlayerEvent::Position(_) => played = true,
                    PlayerEvent::Failed(m) => failed = Some(m),
                    _ => {}
                }
            }
            if let Some(m) = failed {
                attempts.fail(classify(&m), &m, &mut memory);
                break;
            }
            if played {
                attempts.playing();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if !played && attempts.current().is_some() {
            attempts.stalled(Duration::from_secs(20), &mut memory);
        }
    }
    let view = attempts.view();
    eprintln!("winner {:?}", view.winner);
    for r in &view.rows {
        eprintln!("  {} | {}", r.label, r.value);
    }
    eprintln!("verdict {:?}", view.verdict);
    eprintln!("picked {:?}", player.reading().decoder);
    player.stop();
    let _ = player.pin_decoder(None);
    let _ = std::fs::remove_file(&file);
    assert!(played, "no candidate played");
    assert!(
        view.rows.first().is_some_and(|r| r.label.contains("GPU 7")),
        "{view:?}"
    );
    assert_eq!(
        attempts.winner().map(|c| c.hardware),
        Some(true),
        "{view:?}"
    );
    let _ = FailureKind::InitFailed;
}
