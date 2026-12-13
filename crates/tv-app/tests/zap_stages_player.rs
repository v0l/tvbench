#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::{Player, PlayerEvent};

const TUNE_DELAY: Duration = Duration::from_millis(400);
const SEND_STEP: Duration = Duration::from_millis(20);

#[path = "common/wakeup.rs"]
mod wakeup;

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

fn live_ts() -> Option<(Vec<u8>, f64)> {
    let path = std::env::temp_dir().join(format!("tvb-zapstages-{}.ts", std::process::id()));
    let secs = 12.0;
    let ok = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", &format!("testsrc2=size=320x180:rate=25:duration={secs}")])
        .args(["-f", "lavfi", "-i", &format!("sine=frequency=440:duration={secs}")])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
        .args(["-g", "50", "-keyint_min", "50", "-sc_threshold", "0"])
        .args(["-c:a", "mp2", "-f", "mpegts"])
        .arg(&path)
        .status()
        .ok()?
        .success();
    let bytes = std::fs::read(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    ok.then_some((bytes, secs))
}

fn serve_joined_mid_gop(bytes: Vec<u8>, secs: f64) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(s) = conn else { continue };
            let bytes = bytes.clone();
            std::thread::spawn(move || serve_one(s, bytes, secs));
        }
    });
    port
}

fn serve_one(mut s: std::net::TcpStream, bytes: Vec<u8>, secs: f64) {
    {
        let mut req = [0u8; 1024];
        let _ = s.read(&mut req);
        std::thread::sleep(TUNE_DELAY);
        let _ = s.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: video/mp2t\r\n\r\n");
        let packets = bytes.len() / 188;
        let rate = bytes.len() as f64 / secs;
        let join_at = packets / 12 + 3;
        let mut stream: Vec<u8> = bytes[..188 * 2].to_vec();
        stream.extend_from_slice(&bytes[join_at * 188..packets * 188]);
        let started = Instant::now();
        let mut sent = 0usize;
        while sent < stream.len() {
            let due = (started.elapsed().as_secs_f64() * rate) as usize / 188 * 188 + 188 * 8;
            let end = due.min(stream.len()).max(sent + 188);
            if s.write_all(&stream[sent..end]).is_err() {
                return;
            }
            sent = end;
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn every_zap_stage_follows_the_delays_of_a_live_source() {
    let Some(gpu) = lavapipe_gpu() else {
        eprintln!("skipped: no llvmpipe adapter");
        return;
    };
    let Some((bytes, secs)) = live_ts() else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let port = serve_joined_mid_gop(bytes, secs);
    tv_app::audio_sink::use_fake();
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    let sampler = wakeup::WakeupSampler::start(Duration::from_millis(1));
    let started = Instant::now();
    let mut zap = tv_app::zap_stages::ZapStages::begin(started);
    p.start(&format!("http://127.0.0.1:{port}/?src=1&freq=10773&msys=dvbs2&sr=23000"), 0)
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut shown = false;
    while Instant::now() < deadline && !shown {
        for e in p.poll() {
            match e {
                PlayerEvent::Failed(m) => panic!("player failed: {m}"),
                PlayerEvent::Position(_) => shown = true,
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    zap.note_resolved(started);
    if let Some(t) = p.opened_at() {
        zap.note_opened(t);
    }
    zap.note_first_frame(Instant::now());
    let marks = p.stream_marks().expect("a live tuner url is tapped");
    zap.note_marks(marks);
    p.stop();
    let lateness = sampler.finish();
    let slack = SEND_STEP + Duration::from_secs_f32((lateness.max_ms + lateness.p50_ms) / 1000.0);
    assert!(shown, "no picture");
    let first_bytes = marks.first_bytes.expect("first bytes").duration_since(started);
    let pat = marks.pat.expect("pat").duration_since(started);
    let pmt = marks.pmt.expect("pmt").duration_since(started);
    let key = marks.key_frame.expect("key frame").duration_since(started);
    let picture = zap.first_frame.unwrap().duration_since(started);
    assert!(first_bytes >= TUNE_DELAY, "first bytes {first_bytes:?}");
    assert!(first_bytes < TUNE_DELAY + slack, "first bytes {first_bytes:?} slack {slack:?}");
    assert!(pat >= first_bytes && pat - first_bytes < SEND_STEP + slack, "pat {pat:?} slack {slack:?}");
    assert!(pmt >= pat && pmt - pat < SEND_STEP + slack, "pmt {pmt:?} slack {slack:?}");
    assert!(
        key >= first_bytes + SEND_STEP,
        "the join is mid GOP, so the key frame comes later: {key:?} after bytes {first_bytes:?}"
    );
    assert!(picture >= key, "picture {picture:?} before key frame {key:?}");
    let names: Vec<_> = zap.rows().iter().map(|r| r.name).collect();
    assert!(names.contains(&"PAT wait") && names.contains(&"First key frame"), "{names:?}");
}
