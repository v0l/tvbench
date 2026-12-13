#![cfg(all(target_os = "linux", feature = "desktop"))]

use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use tv_app::data::{Data, RowState, registry_from_config_dir};
use tv_app::lumina_player::LuminaPlayer;
use tv_app::playback::Playback;
use tv_core::media::MediaItem;
use tv_core::provider::Ctx;

fn software_gpu() -> Option<std::sync::Arc<Gpu>> {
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

fn is_uhd_hevc(item: &MediaItem) -> bool {
    item.media.video.as_ref().is_some_and(|v| {
        v.codec
            .as_deref()
            .is_some_and(|c| matches!(c.to_lowercase().as_str(), "hevc" | "h265"))
            && v.width.unwrap_or(0) >= 3800
    })
}

#[test]
fn an_uhd_hevc_item_from_the_configured_library_plays_through_the_attempts_path() {
    if std::env::var_os("TVBENCH_REAL_LIBRARY").is_none() {
        eprintln!("set TVBENCH_REAL_LIBRARY=1 with a copied TVBENCH_CONFIG_DIR, under gpu-run 1");
        return;
    }
    assert_eq!(std::env::var("CUDA_VISIBLE_DEVICES").as_deref(), Ok("1"));
    let Some(gpu) = software_gpu() else {
        eprintln!("no software renderer");
        return;
    };
    lumina_video_core::audio_output::set_null_output(true);
    let (registry, failures) = registry_from_config_dir();
    eprintln!("provider failures: {}", failures.len());
    let data = Data::new(registry);
    let ctx = Ctx::default();
    let mut found: Vec<MediaItem> = Vec::new();
    for row in data.home_rows_blocking(&ctx) {
        if let RowState::Ready(items) = row.state {
            found.extend(items.into_iter().map(|b| b.item).filter(is_uhd_hevc));
        }
    }
    for q in ["a", "e", "the"] {
        let hits = pollster::block_on(data.registry.search(&ctx, q, 60));
        found.extend(hits.into_iter().map(|b| b.item).filter(is_uhd_hevc));
    }
    found.sort_by_key(|i| i.id.to_string());
    found.dedup_by_key(|i| i.id.to_string());
    let hdr_first = found
        .iter()
        .position(|i| i.colour.as_ref().is_some_and(|c| c.range.is_hdr()));
    eprintln!("uhd hevc items found: {}", found.len());
    let item = found
        .get(hdr_first.unwrap_or(0))
        .expect("no 4K HEVC item in the library")
        .clone();
    let v = item.media.video.clone().unwrap();
    eprintln!(
        "item: {}x{:?} {:?} range {:?}",
        v.width.unwrap(),
        v.height,
        v.codec,
        item.colour.as_ref().map(|c| c.range)
    );
    let player = LuminaPlayer::new(gpu, SCENE_FORMAT);
    let mut pb = Playback::new(Box::new(player));
    pb.play(&data, &item.id);
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut last = String::new();
    while Instant::now() < deadline {
        pb.tick(&data);
        if let Some(view) = pb.decoder_attempts() {
            let now = format!("{view:?}");
            if now != last {
                last = now;
            }
            if view.winner.is_some() {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let view = pb.decoder_attempts().expect("attempts were planned");
    eprintln!("winner: {:?}", view.winner);
    for r in &view.rows {
        eprintln!("  {} | {}", r.label, r.value);
    }
    eprintln!("verdict: {:?}", view.verdict);
    eprintln!("reading decoder: {:?}", pb.player.reading().decoder);
    let info = pb
        .session
        .as_ref()
        .and_then(|s| s.stream_info.as_ref())
        .cloned();
    eprintln!("stream info: {info:?}");
    pb.player.stop();
    assert!(view.winner.is_some(), "nothing played: {view:?}");
}
