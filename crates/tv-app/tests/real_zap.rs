#![cfg(all(target_os = "linux", feature = "desktop"))]

use std::sync::Arc;
use std::time::{Duration, Instant};

use glass_bench_render::{Gpu, SCENE_FORMAT};
use tv_app::data::Data;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::playback::Playback;
use tv_core::provider::{Ctx, Provider};
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book;
use tv_providers::tuner::provider::{Tuner, build_backend};

fn lavapipe_gpu() -> Option<Arc<Gpu>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpu = Gpu::with_instance(instance, None).ok()?;
    gpu.adapter_name()
        .to_lowercase()
        .contains("llvmpipe")
        .then(|| Arc::new(gpu))
}

fn released(addr: &str) -> bool {
    let url = format!("{}/state.json", addr.trim_end_matches('/'));
    let Ok(mut r) = ureq::get(&url).call() else {
        return false;
    };
    let Ok(t) = r.body_mut().read_to_string() else {
        return false;
    };
    let list = |key: &str| -> Vec<String> {
        t.split(&format!("\"{key}\":["))
            .nth(1)
            .and_then(|s| s.split(']').next())
            .map(|l| l.split(',').map(|v| v.trim().to_string()).collect())
            .unwrap_or_default()
    };
    list("ad_stream").iter().all(|v| v == "-1") && list("ad_enabled").iter().all(|v| v != "1")
}

fn wait_released(addr: &str) -> Duration {
    let started = Instant::now();
    while !released(addr) && started.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(500));
    }
    started.elapsed()
}

fn zap(pb: &mut Playback, data: &Data, id: &tv_core::media::MediaId) -> Option<String> {
    pb.play(data, id);
    let deadline = Instant::now() + Duration::from_secs(40);
    while Instant::now() < deadline {
        pb.tick(data);
        if let Some(f) = pb.take_failure() {
            return Some(format!("failed: {f}"));
        }
        if pb.zap.total_ms().is_some() {
            let pick = pb
                .decoder_attempts()
                .map(|a| a.winner.unwrap_or_default())
                .unwrap_or_default();
            return Some(format!("{} | decoder {pick}", pb.zap.log_line()));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    None
}

#[test]
#[ignore]
fn real_zaps_from_cold_and_between_channels() {
    let Ok(addr) = std::env::var("TVBENCH_REAL_SATIP") else {
        return;
    };
    let scan = std::env::var("TVBENCH_REAL_SCAN").expect("TVBENCH_REAL_SCAN");
    let names: Vec<String> = std::env::var("TVBENCH_ZAP_CHANNELS")
        .unwrap_or_else(|_| "BBC One NE HD,CBeebies HD".into())
        .split(',')
        .map(|s| s.to_string())
        .collect();
    let rounds: usize = std::env::var("TVBENCH_ZAP_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let dir = std::env::temp_dir().join(format!("tvb-real-zap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(&scan, dir.join("tuner-real.json")).unwrap();
    book::set_dir(Some(dir));
    let tuner = Arc::new(Tuner::new(
        "real",
        "Astra",
        build_backend("satip", &addr, &Default::default()).unwrap(),
    ));
    let chans = pollster::block_on(tuner.live().unwrap().channels(&Ctx::new(1))).unwrap();
    let ids: Vec<_> = names
        .iter()
        .map(|n| {
            chans
                .iter()
                .find(|c| c.item.title == *n)
                .unwrap_or_else(|| panic!("{n} not in the book"))
                .item
                .id
                .clone()
        })
        .collect();
    let addr_state = addr.clone();
    let mut r = Registry::new();
    r.add_instance(
        ProviderEntry {
            id: "real".into(),
            kind: "tuner".into(),
            enabled: true,
            name: Some("Astra".into()),
            url: Some(addr),
            path: None,
            credentials: None,
            options: Default::default(),
        },
        tuner,
    );
    let data = Data::new(r);
    let gpu = lavapipe_gpu().expect("lavapipe");
    lumina_video_core::audio_output::set_null_output(true);
    let mut pb = Playback::new(Box::new(LuminaPlayer::new(gpu, SCENE_FORMAT)));
    for (n, id) in ids.iter().enumerate() {
        for k in 0..rounds {
            pb.stop(&data);
            let waited = wait_released(&addr_state);
            let line = zap(&mut pb, &data, id);
            println!(
                "COLD {} #{k} (box released after {} ms): {}",
                names[n],
                waited.as_millis(),
                line.unwrap_or_else(|| "no picture in 40 s".into())
            );
        }
    }
    for k in 0..rounds {
        for (n, id) in ids.iter().enumerate() {
            pb.stop(&data);
            let waited = wait_released(&addr_state);
            let line = zap(&mut pb, &data, id);
            println!(
                "SWITCH to {} #{k} (box released after {} ms): {}",
                names[n],
                waited.as_millis(),
                line.unwrap_or_else(|| "no picture in 40 s".into())
            );
        }
    }
    pb.stop(&data);
}
