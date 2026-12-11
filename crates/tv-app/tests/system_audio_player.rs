#![cfg(target_os = "linux")]

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;
use tv_core::audio::settings::SinkTarget;

const SINK: &str = "tvb-proof-player";

struct NullSink(Child);

impl NullSink {
    fn create() -> Option<NullSink> {
        let mut cli = Command::new("pw-cli")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let line = format!(
            "create-node adapter {{ factory.name=support.null-audio-sink node.name={SINK} media.class=Audio/Sink object.linger=false audio.position=[FL FR] }}\n"
        );
        cli.stdin.as_mut()?.write_all(line.as_bytes()).ok()?;
        std::thread::sleep(Duration::from_millis(1500));
        let dump = Command::new("pw-dump").output().ok()?;
        String::from_utf8_lossy(&dump.stdout)
            .contains(SINK)
            .then_some(NullSink(cli))
    }
}

impl Drop for NullSink {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn record(path: &std::path::Path, secs: u64) -> Child {
    let child = Command::new("timeout")
        .arg(secs.to_string())
        .args(["pw-record", "--target", SINK, "-P", "stream.capture.sink=true"])
        .args(["--rate", "48000", "--channels", "2", "--format", "s16"])
        .arg(path)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(800));
    child
}

fn rms(path: &std::path::Path) -> f64 {
    let bytes = std::fs::read(path).unwrap_or_default();
    let samples: Vec<f64> = bytes
        .get(44..)
        .unwrap_or(&[])
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| i16::from_le_bytes(*c) as f64)
        .collect();
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64).sqrt()
}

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

fn clip(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let out = dir.join("tone.mkv");
    let ok = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=0x00ff00:s=320x240:r=25:d=8"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=8"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(&out)
        .status()
        .ok()?
        .success();
    ok.then_some(out)
}

#[test]
fn the_player_puts_the_clip_sound_on_the_null_sink_monitor_through_the_sound_server() {
    let Some(gpu) = lavapipe_gpu() else {
        eprintln!("no lavapipe, skipping");
        return;
    };
    tv_app::audio_sink::use_real();
    let Some(_sink) = NullSink::create() else {
        eprintln!("no PipeWire, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let Some(video) = clip(dir.path()) else {
        eprintln!("no ffmpeg, skipping");
        return;
    };
    let silent = dir.path().join("silent.wav");
    record(&silent, 3).wait().unwrap();
    let floor = rms(&silent);

    let played = dir.path().join("played.wav");
    let mut rec = record(&played, 9);
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    p.set_audio_target(&SinkTarget::Named(SINK.to_string()), 2);
    p.start(&format!("file://{}", video.display()), 0).unwrap();
    let until = Instant::now() + Duration::from_secs(7);
    while Instant::now() < until {
        let _ = p.poll();
        std::thread::sleep(Duration::from_millis(15));
    }
    p.stop();
    rec.wait().unwrap();
    let level = rms(&played);
    eprintln!("baseline rms {floor}, player rms {level}");
    assert!(
        level > floor * 10.0 + 100.0,
        "player rms {level} is not above the silent baseline {floor}"
    );
}
