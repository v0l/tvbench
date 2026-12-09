#![cfg(target_os = "linux")]

use std::process::Command;
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::{PipelineReading, Player, PlayerEvent};
use tv_core::deinterlace::{Mode, Quality, Settings};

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

fn make(name: &str, interlaced: bool) -> Option<std::path::PathBuf> {
    let path = std::env::temp_dir().join(format!("tvb-rate-{}-{name}.ts", std::process::id()));
    let rate = if interlaced { 50 } else { 25 };
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", &format!("testsrc2=size=640x360:rate={rate}:duration=12")])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=12"]);
    if interlaced {
        cmd.args(["-vf", "interlace=scan=tff", "-flags", "+ilme+ildct"])
            .args(["-x264opts", "tff=1"]);
    }
    cmd.args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "mp2", "-f", "mpegts"])
        .arg(&path);
    cmd.status().ok().filter(|s| s.success())?;
    Some(path)
}

fn play(gpu: &std::sync::Arc<Gpu>, file: &std::path::Path, mode: Mode) -> PipelineReading {
    tv_app::audio_sink::use_fake();
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    p.set_deinterlace(Settings {
        mode,
        quality: Quality::Bob,
    });
    p.start(&format!("file://{}", file.display()), 0).unwrap();
    let t = Instant::now();
    let mut last = PipelineReading::default();
    while t.elapsed() < Duration::from_secs(9) {
        for e in p.poll() {
            if let PlayerEvent::Failed(m) = e {
                panic!("player failed: {m}");
            }
        }
        std::thread::sleep(Duration::from_millis(8));
        if t.elapsed() > Duration::from_secs(6) {
            last = p.reading();
        }
    }
    p.stop();
    last
}

#[test]
fn an_interlaced_stream_reads_the_field_rate_and_a_progressive_one_the_frame_rate() {
    let Some(gpu) = lavapipe_gpu() else {
        eprintln!("skipped: no llvmpipe adapter");
        return;
    };
    let (Some(intl), Some(prog)) = (make("intl", true), make("prog", false)) else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let on = play(&gpu, &intl, Mode::Auto);
    let off = play(&gpu, &intl, Mode::Off);
    let progressive = play(&gpu, &prog, Mode::Auto);
    let _ = std::fs::remove_file(intl);
    let _ = std::fs::remove_file(prog);
    let shown = on.fps.expect("fps while deinterlacing");
    let d = on.deinterlaced.expect("deinterlacing is on");
    eprintln!(
        "interlaced Auto: {shown:.2} fps from {:.2} frame fps; Off: {:?}; progressive: {:?}",
        d.frame_fps, off.fps, progressive.fps
    );
    assert!((shown - 50.0).abs() < 4.0, "field rate {shown}");
    assert!((d.frame_fps - 25.0).abs() < 2.0, "frame rate {}", d.frame_fps);
    assert!(off.deinterlaced.is_none());
    assert!((off.fps.unwrap() - 25.0).abs() < 2.0);
    assert!(progressive.deinterlaced.is_none());
    assert!((progressive.fps.unwrap() - 25.0).abs() < 2.0);
}
