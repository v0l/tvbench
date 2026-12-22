use std::time::{Duration, Instant};

use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

fn main() {
    let url = std::env::args().nth(1).expect("url");
    let secs: f64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(8.0);
    lumina_video_core::audio_output::set_null_output(true);
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu =
        std::sync::Arc::new(glass_bench_render::Gpu::with_instance(instance, None).expect("gpu"));
    let mut p = LuminaPlayer::new(gpu, glass_bench_render::SCENE_FORMAT);
    let started = Instant::now();
    p.start_audio_only(&url, 0).unwrap();
    let mut first_sound = None;
    let mut pos = 0.0;
    let mut tracks = String::new();
    while started.elapsed().as_secs_f64() < secs {
        for e in p.poll() {
            match e {
                PlayerEvent::Position(t) => pos = t,
                PlayerEvent::Failed(m) => {
                    println!("FAILED {m}");
                    return;
                }
                PlayerEvent::Tracks(t) => {
                    tracks = t
                        .iter()
                        .map(|t| {
                            format!("{:?} {:?} Hz {:?} ch", t.codec, t.sample_rate, t.channels)
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                }
                _ => {}
            }
        }
        if first_sound.is_none() && p.audio_reading().is_some_and(|r| r.frames > 0) {
            first_sound = Some(started.elapsed());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let r = p.audio_reading().unwrap_or_default();
    println!(
        "RESULT first_sound_ms={:?} pos={pos:.2} wall={:.2} frames={} rms={:.3} peak={:.3} tracks=[{tracks}]",
        first_sound.map(|d| d.as_millis()),
        started.elapsed().as_secs_f64(),
        r.frames,
        r.rms,
        r.peak,
    );
    p.stop();
}
