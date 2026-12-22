use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;

fn main() {
    let url = std::env::args().nth(1).unwrap();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu = std::sync::Arc::new(Gpu::with_instance(instance, None).unwrap());
    lumina_video_core::audio_output::set_null_output(true);
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    p.start(&url, 0).unwrap();
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        for e in p.poll() {
            if let PlayerEvent::Tracks(tr) = e {
                for a in tr.iter().filter(|x| x.kind == "audio") {
                    println!(
                        "track {} lang={:?} codec={:?} description={} selected={}",
                        a.id, a.lang, a.codec, a.description, a.selected
                    );
                }
                println!("--");
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
