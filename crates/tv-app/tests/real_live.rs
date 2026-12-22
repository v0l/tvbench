use std::sync::Arc;
use std::time::Duration;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::stage::Stage;
use tv_core::provider::{Ctx, Provider};
use tv_core::registry::{ProviderEntry, Registry};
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

#[test]
#[ignore]
fn real_minisatip_guide_for_the_first_twenty_channels_and_stills() {
    let Ok(addr) = std::env::var("TVBENCH_REAL_SATIP") else {
        return;
    };
    let scan = std::env::var("TVBENCH_REAL_SCAN").expect("TVBENCH_REAL_SCAN");
    let dir = std::env::temp_dir().join(format!("tvb-real-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(&scan, dir.join("tuner-real.json")).unwrap();
    book::set_dir(Some(dir.clone()));
    let expected = ChannelBook::load(&dir.join("tuner-real.json"))
        .services
        .len();
    let backend = build_backend("satip", &addr, &Default::default()).unwrap();
    let tuner =
        Arc::new(Tuner::new("real", "Astra", backend).with_guide_wait(Duration::from_secs(40)));
    let live = tuner.live().unwrap();
    let ctx = Ctx::new(1);
    let chans = pollster::block_on(live.channels(&ctx)).unwrap();
    println!(
        "channels in the list: {} (book has {expected})",
        chans.len()
    );
    assert_eq!(chans.len(), expected);
    let rte: Vec<_> = chans
        .iter()
        .filter(|c| c.item.title.starts_with("RT"))
        .collect();
    println!(
        "RTE channels: {:?}",
        rte.iter()
            .map(|c| (
                c.number.clone().unwrap(),
                c.item.title.clone(),
                c.item.overview.is_some()
            ))
            .collect::<Vec<_>>()
    );
    assert!(rte.iter().any(|c| c.item.title.starts_with("RTÉ One")));

    let mut wanted: Vec<_> = chans.iter().take(20).map(|c| c.item.id.clone()).collect();
    if let Some(one) = chans
        .iter()
        .find(|c| c.item.title.starts_with("RTÉ One HD"))
    {
        wanted.push(one.item.id.clone());
    }
    assert!(idle(&addr), "the box has a stream open, not tuning");
    let msg = pollster::block_on(live.refresh_guide(&ctx, &wanted)).unwrap();
    println!("refresh: {msg}");
    let guides = pollster::block_on(live.guides(&ctx, &wanted)).unwrap();
    let filled = guides.iter().filter(|(_, g)| !g.is_empty()).count();
    println!("channels with guide among {}: {filled}", wanted.len());
    for (id, g) in &guides {
        let name = chans
            .iter()
            .find(|c| c.item.id == *id)
            .unwrap()
            .item
            .title
            .clone();
        println!(
            "  {name}: {} events, first {:?}",
            g.len(),
            g.first().map(|p| &p.title)
        );
    }
    assert!(filled >= 10);

    let mut r = Registry::new();
    r.add_instance(
        ProviderEntry {
            id: "real".into(),
            kind: "tuner".into(),
            enabled: true,
            name: Some("Astra".into()),
            url: Some(addr.clone()),
            path: None,
            credentials: None,
            options: Default::default(),
        },
        tuner.clone(),
    );
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.open_tab(tv_app::nav::Destination::Live.index());
    for _ in 0..800 {
        a.step(1.0 / 60.0);
        if a.live_view().is_some_and(|v| {
            !v.loading
                && v.model.count() == expected
                && v.model.rows_missing_guide(0, 12, 1).is_empty()
        }) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    a.settle(0.5);
    println!(
        "rows in the live view: {}",
        a.live_view().unwrap().model.count()
    );
    assert_eq!(a.live_view().unwrap().model.count(), expected);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let shots = std::env::var("TVBENCH_SHOTS").unwrap();
    let shot = |a: &mut App, st: &mut Stage, w: f32, h: f32, name: &str| {
        for _ in 0..8 {
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(st, w, h);
            a.step(1.0 / 60.0);
        }
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&shots).join(format!("{name}_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    };
    for (w, h) in [(1920.0, 1080.0), (390.0, 844.0)] {
        a.press(Key::Right);
        shot(&mut a, &mut st, w, h, "full_live_top");
    }
    let row = a
        .live_view()
        .unwrap()
        .model
        .channels()
        .iter()
        .position(|c| c.name.starts_with("RTÉ One HD"))
        .unwrap();
    {
        let v = a.live_view_mut().unwrap();
        v.model.jump_to_row(row);
    }
    shot(&mut a, &mut st, 1920.0, 1080.0, "full_live_rte");
    for _ in 0..300 {
        a.step(1.0 / 60.0);
        if a.live_view()
            .unwrap()
            .model
            .focused_channel()
            .is_some_and(|c| c.guide_loaded)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    shot(&mut a, &mut st, 1920.0, 1080.0, "full_live_rte");
    shot(&mut a, &mut st, 390.0, 844.0, "full_live_rte");

    let hits = pollster::block_on(tv_core::provider::Search::search(
        &*tuner,
        &ctx,
        "rte",
        tv_core::provider::PageRequest::first(50),
    ))
    .unwrap();
    println!(
        "search rte: {:?}",
        hits.items
            .iter()
            .map(|i| i.title.clone())
            .collect::<Vec<_>>()
    );
    assert!(hits.items.len() >= 5);
    let _ = std::fs::remove_dir_all(dir);
}
