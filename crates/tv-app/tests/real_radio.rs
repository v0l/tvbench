#![cfg(target_os = "linux")]

use std::sync::Arc;
use std::time::{Duration, Instant};

use glass_bench_render::Gpu;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::lumina_player::LuminaPlayer;
use tv_app::player::Player;
use tv_core::provider::{Ctx, Provider};
use tv_providers::tuner::book::{self, ChannelBook};
use tv_providers::tuner::provider::{Tuner, build_backend};

fn idle(addr: &str) -> bool {
    let url = format!("{}/state.json", addr.trim_end_matches('/'));
    let Ok(mut r) = ureq::get(&url).call() else {
        return false;
    };
    let Ok(t) = r.body_mut().read_to_string() else {
        return false;
    };
    t.split("\"ad_stream\":[")
        .nth(1)
        .and_then(|s| s.split(']').next())
        .is_some_and(|l| l.split(',').all(|v| v.trim() == "-1"))
}

fn play_real(name: &str, gpu: Arc<Gpu>, addr: &str, dir: &std::path::Path) {
    assert!(idle(addr), "the box has a stream open, not tuning");
    let backend = build_backend("satip", addr, &Default::default()).unwrap();
    let tuner = Arc::new(Tuner::new("real", "Astra", backend));
    let ctx = Ctx::new(1);
    let chans = pollster::block_on(tuner.live().unwrap().channels(&ctx)).unwrap();
    let c = chans
        .iter()
        .find(|c| c.item.title == name)
        .expect("service in the book");
    assert!(c.radio);
    let streams = pollster::block_on(tuner.playable().unwrap().streams(&ctx, &c.item.id)).unwrap();
    assert!(streams[0].audio_only);
    println!("REAL {name}: {}", streams[0].url);
    lumina_video_core::audio_output::set_null_output(true);
    let mut p = LuminaPlayer::new(gpu, glass_bench_render::SCENE_FORMAT);
    p.start_audio_only(&streams[0].url, 0).unwrap();
    let t = Instant::now();
    let mut first = None;
    let mut codec = None;
    while t.elapsed() < Duration::from_secs(10) {
        for e in p.poll() {
            match e {
                PlayerEvent::Position(_) if first.is_none() => first = Some(t.elapsed()),
                PlayerEvent::Tracks(t) => codec = t.first().and_then(|x| x.codec.clone()),
                PlayerEvent::Failed(m) => panic!("failed: {m}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let r = p.audio_reading().unwrap();
    println!("REAL {name}: first audio after {first:?}, codec {codec:?}, sink {r:?}");
    p.stop();
    let _ = dir;
    assert!(r.frames > 48_000 * 3, "too few decoded frames: {r:?}");
    assert!(r.rms > 0.002, "silence: {r:?}");
}

#[test]
#[ignore]
fn real_minisatip_radio_services_play_audio_only() {
    let Ok(addr) = std::env::var("TVBENCH_REAL_SATIP") else {
        return;
    };
    let scan = std::env::var("TVBENCH_REAL_SCAN").expect("TVBENCH_REAL_SCAN");
    let dir = std::env::temp_dir().join(format!("tvb-real-radio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(&scan, dir.join("tuner-real.json")).unwrap();
    book::set_dir(Some(dir.clone()));
    let _ = ChannelBook::load(&dir.join("tuner-real.json"));
    let gpu = Arc::new(Gpu::headless().unwrap());
    play_real("RTÉ Radio 1", gpu.clone(), &addr, &dir);
    let wait = Instant::now();
    while !idle(&addr) || wait.elapsed() < Duration::from_secs(35) {
        std::thread::sleep(Duration::from_secs(1));
        if wait.elapsed() > Duration::from_secs(90) {
            panic!("box never went idle");
        }
    }
    play_real("BBC R4 Extra", gpu, &addr, &dir);
}
