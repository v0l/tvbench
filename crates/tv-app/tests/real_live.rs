use std::sync::Arc;
use std::time::Duration;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_core::provider::{Ctx, Provider};
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book;
use tv_providers::tuner::provider::{Tuner, build_backend};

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
    let backend = build_backend("satip", &addr, &Default::default()).unwrap();
    let tuner = Arc::new(
        Tuner::new("real", "Astra", backend).with_guide_wait(Duration::from_secs(40)),
    );
    let live = tuner.live().unwrap();
    let ctx = Ctx::new(1);
    let chans = pollster::block_on(live.channels(&ctx)).unwrap();
    println!("channels in the list: {}", chans.len());
    assert_eq!(chans.len(), 217);
    let first: Vec<_> = chans.iter().take(20).map(|c| c.item.id.clone()).collect();
    let msg = pollster::block_on(live.refresh_guide(&ctx, &first)).unwrap();
    println!("refresh: {msg}");
    let guides = pollster::block_on(live.guides(&ctx, &first)).unwrap();
    let filled = guides.iter().filter(|(_, g)| !g.is_empty()).count();
    println!("channels with guide among the first 20: {filled}");
    for (id, g) in &guides {
        let name = chans.iter().find(|c| c.item.id == *id).unwrap().item.title.clone();
        println!("  {name}: {} events, first {:?}", g.len(), g.first().map(|p| &p.title));
    }
    assert!(filled >= 10, "only {filled} of 20 channels got guide data");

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
        tuner.clone(),
    );
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.open_tab(tv_app::nav::Destination::Live.index());
    for _ in 0..600 {
        a.step(1.0 / 60.0);
        if a.live_view().is_some_and(|v| {
            !v.loading && v.model.count() == 217 && v.model.rows_missing_guide(0, 12, 1).is_empty()
        }) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    a.settle(0.5);
    let v = a.live_view().unwrap();
    println!("rows in the live view: {}", v.model.count());
    assert_eq!(v.model.count(), 217);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let shots = std::env::var("TVBENCH_SHOTS").unwrap();
    for (w, h) in [(1920.0, 1080.0), (390.0, 844.0)] {
        for _ in 0..8 {
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
            a.step(1.0 / 60.0);
        }
        a.press(Key::Right);
        for _ in 0..4 {
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
            a.step(1.0 / 60.0);
        }
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&shots).join(format!("real_live_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
    let _ = std::fs::remove_dir_all(dir);
}
