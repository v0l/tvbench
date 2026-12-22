#![cfg(target_os = "linux")]

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::player_api::PlayerEvent;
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
        let sink = NullSink(cli);
        wait_for(Duration::from_secs(20), || {
            Command::new("pw-dump")
                .output()
                .is_ok_and(|d| String::from_utf8_lossy(&d.stdout).contains(SINK))
        })
        .then_some(sink)
    }
}

fn wait_for(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

impl Drop for NullSink {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Recording(Child);

const WAV_HEADER: u64 = 44;
const CAPTURE_BYTES_PER_SEC: u64 = 48_000 * 2 * 2;

fn record(path: &std::path::Path) -> Recording {
    let child = Command::new("pw-record")
        .args(["--target", SINK, "-P", "stream.capture.sink=true"])
        .args(["--rate", "48000", "--channels", "2", "--format", "s16"])
        .arg(path)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let flowing = wait_for(Duration::from_secs(20), || {
        std::fs::metadata(path).is_ok_and(|m| m.len() > WAV_HEADER)
    });
    assert!(flowing, "pw-record never wrote a sample");
    Recording(child)
}

impl Recording {
    fn until_bytes(mut self, path: &std::path::Path, bytes: u64) {
        let start = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        wait_for(Duration::from_secs(30), || {
            std::fs::metadata(path).is_ok_and(|m| m.len() >= start + bytes)
        });
        self.stop();
    }

    fn stop(&mut self) {
        let _ = Command::new("kill")
            .args(["-INT", &self.0.id().to_string()])
            .status();
        let _ = self.0.wait();
    }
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
    lumina_video_core::audio_output::set_null_output(false);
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
    record(&silent).until_bytes(&silent, CAPTURE_BYTES_PER_SEC);
    let floor = rms(&silent);

    let played = dir.path().join("played.wav");
    let mut rec = record(&played);
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    p.set_audio_target(&SinkTarget::Named(SINK.to_string()), 2);
    p.start(&format!("file://{}", video.display()), 0).unwrap();
    let mut position = 0.0f64;
    let played_enough = wait_for(Duration::from_secs(40), || {
        for e in p.poll() {
            if let PlayerEvent::Position(t) = e {
                position = position.max(t);
            }
        }
        position >= 3.0
    });
    p.stop();
    rec.stop();
    assert!(played_enough, "the player only reached {position} s");
    let level = rms(&played);
    eprintln!("baseline rms {floor}, player rms {level}");
    assert!(
        level > floor * 10.0 + 100.0,
        "player rms {level} is not above the silent baseline {floor}"
    );
}
