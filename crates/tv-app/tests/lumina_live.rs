#![cfg(target_os = "linux")]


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

#[test]
fn lumina_plays_a_generated_mpeg_ts_file_without_a_vaapi_post_processor() {
    let Some(gpu) = lavapipe_gpu() else {
        eprintln!("skipped: no llvmpipe adapter");
        return;
    };
    let ts = std::env::temp_dir().join(format!("tvb-live-{}.ts", std::process::id()));
    let made = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=1280x720:rate=25:duration=20",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=20"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "mp2"])
        .args(["-f", "mpegts"])
        .arg(&ts)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !made {
        eprintln!("skipped: no ffmpeg");
        return;
    }
    lumina_video_core::audio_output::set_null_output(true);
    let mut player = LuminaPlayer::new(gpu, SCENE_FORMAT);
    player
        .start(
            &std::env::var("TVB_LIVE_URL").unwrap_or_else(|_| format!("file://{}", ts.display())),
            0,
        )
        .unwrap();
    let mut failed = None;
    let mut positions = 0;
    tv_wait::until("playback progress", || {
        for e in player.poll() {
            match e {
                PlayerEvent::Failed(m) => failed = Some(m),
                PlayerEvent::Position(_) => positions += 1,
                _ => {}
            }
        }
        failed.is_some() || positions > 5
    });
    let overlay = tv_app::play_metrics::stats_lines(&Default::default(), Some(&player.reading()));
    player.stop();
    let _ = std::fs::remove_file(ts);
    assert!(failed.is_none(), "lumina failed: {failed:?}");
    assert!(
        overlay.iter().any(|l| l.contains("pos ")) && !overlay.join("\n").contains("pos 0.0 s"),
        "{overlay:?}"
    );
    assert!(
        positions > 5,
        "no playback progress ({positions} positions)"
    );
}
