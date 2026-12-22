#![cfg(target_os = "linux")]

use std::process::Command;
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::deinterlace::policy::{Mode, Quality, Settings};
use lumina_video_core::player_api::{PipelineReading, PlayerEvent};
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

fn make(name: &str, interlaced: bool) -> Option<std::path::PathBuf> {
    let path = std::env::temp_dir().join(format!("tvb-rate-{}-{name}.ts", std::process::id()));
    let rate = if interlaced { 50 } else { 25 };
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-loglevel", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=size=640x360:rate={rate}:duration=12"),
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=12"]);
    if interlaced {
        cmd.args(["-vf", "interlace=scan=tff", "-flags", "+ilme+ildct"])
            .args(["-x264opts", "tff=1"]);
    }
    cmd.args([
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
    ])
    .args(["-c:a", "mp2", "-f", "mpegts"])
    .arg(&path);
    cmd.status().ok().filter(|s| s.success())?;
    Some(path)
}

fn play(gpu: &std::sync::Arc<Gpu>, file: &std::path::Path, mode: Mode) -> PipelineReading {
    lumina_video_core::audio_output::set_null_output(true);
    let mut p = LuminaPlayer::new(gpu.clone(), SCENE_FORMAT);
    p.set_deinterlace(Settings {
        mode,
        quality: Quality::Bob,
    });
    p.start(&format!("file://{}", file.display()), 0).unwrap();
    let deadline = Instant::now() + Duration::from_secs(40);
    let mut position = 0.0f64;
    let mut settled_at = None;
    while Instant::now() < deadline {
        for e in p.poll() {
            match e {
                PlayerEvent::Failed(m) => panic!("player failed: {m}"),
                PlayerEvent::Position(t) => position = position.max(t),
                _ => {}
            }
        }
        if position >= 1.0 && settled_at.is_none() {
            settled_at = Some(position);
        }
        if settled_at.is_some_and(|s| position >= s + METER_WINDOW_SECS) {
            break;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    let last = p.reading();
    p.stop();
    assert!(
        settled_at.is_some_and(|s| position >= s + METER_WINDOW_SECS),
        "played only to {position}"
    );
    last
}

const METER_WINDOW_SECS: f64 = 2.5;

fn readings() -> Option<(PipelineReading, PipelineReading, PipelineReading)> {
    let Some(gpu) = lavapipe_gpu() else {
        eprintln!("skipped: no llvmpipe adapter");
        return None;
    };
    let (Some(intl), Some(prog)) = (make("intl", true), make("prog", false)) else {
        eprintln!("skipped: no ffmpeg");
        return None;
    };
    let on = play(&gpu, &intl, Mode::Auto);
    let off = play(&gpu, &intl, Mode::Off);
    let progressive = play(&gpu, &prog, Mode::Auto);
    let _ = std::fs::remove_file(intl);
    let _ = std::fs::remove_file(prog);
    eprintln!(
        "interlaced Auto: {:?} fps from {:?}; Off: {:?}; progressive: {:?}",
        on.fps,
        on.deinterlaced.as_ref().map(|d| d.frame_fps),
        off.fps,
        progressive.fps
    );
    Some((on, off, progressive))
}

#[test]
fn an_interlaced_stream_reads_the_field_rate_and_a_progressive_one_the_frame_rate() {
    let Some((on, off, progressive)) = readings() else {
        return;
    };
    let shown = on.fps.expect("fps while deinterlacing");
    let d = on.deinterlaced.expect("deinterlacing is on");
    assert!(
        shown >= d.frame_fps - 1.0,
        "field rate {shown} against frame rate {}",
        d.frame_fps
    );
    assert!(off.deinterlaced.is_none());
    assert!(off.fps.is_some_and(|f| f > 0.0), "{:?}", off.fps);
    assert!(progressive.deinterlaced.is_none());
    assert!(
        progressive.fps.is_some_and(|f| f > 0.0),
        "{:?}",
        progressive.fps
    );
}

#[test]
#[ignore = "rates against wall time, run with the slow profile on an idle machine"]
fn on_an_idle_machine_the_field_rate_is_twice_the_frame_rate() {
    let Some((on, off, progressive)) = readings() else {
        return;
    };
    let shown = on.fps.expect("fps while deinterlacing");
    let d = on.deinterlaced.expect("deinterlacing is on");
    assert!((shown - 50.0).abs() < 4.0, "field rate {shown}");
    assert!(
        (d.frame_fps - 25.0).abs() < 2.0,
        "frame rate {}",
        d.frame_fps
    );
    assert!((off.fps.unwrap() - 25.0).abs() < 2.0);
    assert!((progressive.fps.unwrap() - 25.0).abs() < 2.0);
}
