#![cfg(feature = "tuner")]

use std::time::{Duration, Instant};

use tv_core::provider::{Ctx, Provider};
use tv_providers::tuner::background::{GuideState, state_path_for};
use tv_providers::tuner::book::{self, ChannelBook, GuideCache};
use tv_providers::tuner::provider::{Tuner, build_backend};

#[test]
#[ignore]
fn real_background_guide_reads_three_transponders() {
    let Ok(addr) = std::env::var("TVBENCH_REAL_SATIP") else {
        return;
    };
    let scan = std::env::var("TVBENCH_REAL_SCAN").expect("TVBENCH_REAL_SCAN");
    let dir = std::env::temp_dir().join(format!("tvb-real-bg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(&scan, dir.join("tuner-real.json")).unwrap();
    book::set_dir(Some(dir.clone()));
    let services = ChannelBook::load(&book::path_for("real")).services;
    let backend = build_backend("satip", &addr, &Default::default()).unwrap();
    let t = Tuner::new("real", "Astra", backend);
    let live = t.live().unwrap();
    let total = Instant::now();
    for n in 0..3 {
        let at = Instant::now();
        let p = pollster::block_on(live.background_guide_step(&Ctx::new(1), &[])).unwrap();
        let state = GuideState::load(&state_path_for(&book::guide_path_for("real")));
        println!(
            "transponder {}: {:?} read {} events in {:?} (visited {:?})",
            n + 1,
            p.done,
            p.events_read,
            at.elapsed(),
            state.visited.last()
        );
    }
    println!("total {:?}", total.elapsed());
    let cache = GuideCache::load(&book::guide_path_for("real"));
    let mut per: Vec<(String, usize)> = Vec::new();
    for s in &services {
        let n = cache.entries.iter().filter(|e| e.service_id == s.service_id).count();
        if n > 0 {
            per.push((s.name.clone(), n));
        }
    }
    for (name, n) in &per {
        println!("  {name}: {n} events");
    }
    println!("services with events: {}", per.len());
    assert!(per.len() >= 3);
    let _ = Duration::ZERO;
    let _ = std::fs::remove_dir_all(dir);
}
