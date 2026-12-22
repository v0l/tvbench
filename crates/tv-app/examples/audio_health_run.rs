use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

fn main() {
    tv_app::logging::init_console();
    let url = std::env::args().nth(1).expect("url");
    let secs: u64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let sink = std::env::args().nth(3);
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let real = std::env::var_os("AUDIO_HEALTH_REAL_GPU").is_some();
    let gpu = Gpu::with_instance(instance, None).expect("gpu");
    assert!(
        real || gpu.adapter_name().to_lowercase().contains("llvmpipe"),
        "software renderer only"
    );
    let mut player = LuminaPlayer::new(std::sync::Arc::new(gpu), SCENE_FORMAT);
    if !real {
        player
            .pin_decoder(Some(
                &lumina_video_core::decode_attempts::DecodeCandidate::software("software", 0),
            ))
            .ok();
    }
    match sink {
        Some(name) if name == "default" => {
            player.set_audio_target(&tv_core::audio::settings::SinkTarget::SystemDefault, 2)
        }
        Some(name) => {
            player.set_audio_target(&tv_core::audio::settings::SinkTarget::Named(name), 2)
        }
        None => lumina_video_core::audio_output::set_null_output(true),
    }
    player.start(&url, 0).expect("start");
    let t = Instant::now();
    let mut positions = 0u64;
    while t.elapsed() < Duration::from_secs(secs) {
        for e in player.poll() {
            match e {
                PlayerEvent::Failed(m) => {
                    eprintln!("failed: {m}");
                    player.stop();
                    return;
                }
                PlayerEvent::Position(_) => positions += 1,
                _ => {}
            }
        }
        let _ = player.reading();
        std::thread::sleep(Duration::from_millis(8));
    }
    player.stop();
    eprintln!("positions {positions}");
}
