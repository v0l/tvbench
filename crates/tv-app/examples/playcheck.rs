use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::{Player, PlayerEvent};

fn main() {
    let url = std::env::args().nth(1).expect("url");
    let secs: f64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(8.0);
    if std::env::var_os("PLAYCHECK_REAL_AUDIO").is_none() {
        tv_app::audio_sink::use_fake();
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu = std::sync::Arc::new(Gpu::with_instance(instance, None).expect("gpu"));
    println!("adapter {}", gpu.adapter_name());
    let mut p = LuminaPlayer::new(gpu, SCENE_FORMAT);
    let started = Instant::now();
    p.start(&url, 0).unwrap();
    let mut first_frame = None;
    let mut last_pos = 0.0;
    let mut last_print = Instant::now();
    while started.elapsed().as_secs_f64() < secs {
        for e in p.poll() {
            match e {
                PlayerEvent::Position(t) => last_pos = t,
                PlayerEvent::Failed(m) => {
                    println!("FAILED {m}");
                    return;
                }
                PlayerEvent::Ended { .. } => println!("ended at {last_pos:.2}"),
                PlayerEvent::Tracks(t) => println!("tracks {}", t.len()),
                _ => {}
            }
        }
        if first_frame.is_none() && p.has_frame() {
            first_frame = Some(started.elapsed());
        }
        if last_print.elapsed() > Duration::from_secs(1) {
            last_print = Instant::now();
            let r = p.reading();
            let c = p.counters();
            println!(
                "t={:.1} pos={last_pos:.2} frames={} fps={:?} dropped={:?} size={:?} queue={} decoder={:?} audio={:?}",
                started.elapsed().as_secs_f64(),
                c.frames_decoded,
                r.fps,
                r.dropped_frames,
                r.decoded_size,
                c.queue_depth,
                r.decoder.as_ref().map(|d| (&d.element, &d.reason)),
                tv_app::audio_sink::live().map(|l| (l.device, l.underruns, l.queued_ms)),
            );
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    let r = p.reading();
    let c = p.counters();
    println!(
        "RESULT first_frame_ms={:?} frames={} pos={last_pos:.2} fps={:?} dropped={:?} decoder={:?}",
        first_frame.map(|d| d.as_millis()),
        c.frames_decoded,
        r.fps,
        r.dropped_frames,
        r.decoder.as_ref().map(|d| d.element.clone()),
    );
    if let Some(d) = r.decoder {
        if let Some(why) = d.reason {
            println!("why software: {why}");
        }
        for (i, a) in d.attempts.iter().enumerate() {
            println!("attempt {}: {} {}: {}", i + 1, a.decoder, a.device, a.result);
        }
    }
    p.stop();
}
