#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

fn build_hls(dir: &Path, offset_secs: u32) -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc=s=320x180:r=25:d=12"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=12",
        ])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "25"])
        .args(["-c:a", "aac", "-output_ts_offset", &offset_secs.to_string()])
        .args(["-f", "hls", "-hls_time", "3", "-hls_playlist_type", "vod"])
        .arg("-hls_segment_filename")
        .arg(dir.join("seg%d.ts"))
        .arg(dir.join("index.m3u8"))
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn serve(root: PathBuf, stop: Arc<AtomicBool>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            };
            let root = root.clone();
            std::thread::spawn(move || {
                stream.set_nonblocking(false).ok();
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .trim_start_matches('/')
                    .split('?')
                    .next()
                    .unwrap_or("")
                    .to_string();
                match std::fs::read(root.join(&path)) {
                    Ok(body) => {
                        let kind = if path.ends_with(".m3u8") {
                            "application/vnd.apple.mpegurl"
                        } else {
                            "video/mp2t"
                        };
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(&body);
                    }
                    Err(_) => {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
            });
        }
    });
    port
}

#[test]
fn the_position_readout_starts_at_the_requested_offset_for_an_hls_stream_with_an_mpegts_offset() {
    let Ok(gpu) = Gpu::headless() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("tvb-hls-timeline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    if !build_hls(&dir, 62) {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let port = serve(dir.clone(), Arc::clone(&stop));
    lumina_video_core::audio_output::set_null_output(true);
    let mut player = LuminaPlayer::new(Arc::new(gpu), SCENE_FORMAT);
    player
        .start(&format!("http://127.0.0.1:{port}/index.m3u8"), 0)
        .unwrap();
    let mut readouts = Vec::new();
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until && readouts.len() < 6 {
        for e in player.poll() {
            if let PlayerEvent::Position(t) = e {
                readouts.push(t);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    stop.store(true, Ordering::Relaxed);
    std::fs::remove_dir_all(dir).ok();
    assert!(!readouts.is_empty(), "no position was reported");
    assert!(
        readouts.iter().all(|t| *t < 12.0),
        "readouts ran past the 12 s clip: {readouts:?}"
    );
}
