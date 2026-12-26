use std::sync::Arc;
use std::time::Duration;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::stage::Stage;
use tv_core::provider::{Ctx, Provider};
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book;
use tv_providers::tuner::provider::{Tuner, build_backend};

#[test]
#[ignore]
fn real_guide_read_in_the_background_fills_the_grid_still() {
    let Ok(addr) = std::env::var("TVBENCH_REAL_SATIP") else {
        return;
    };
    let scan = std::env::var("TVBENCH_REAL_SCAN").expect("TVBENCH_REAL_SCAN");
    let shots = std::env::var("TVBENCH_SHOTS").expect("TVBENCH_SHOTS");
    let dir = std::env::temp_dir().join(format!("tvb-real-still-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(&scan, dir.join("tuner-real.json")).unwrap();
    book::set_dir(Some(dir.clone()));
    let tuner = Arc::new(Tuner::new(
        "real",
        "Astra",
        build_backend("satip", &addr, &Default::default()).unwrap(),
    ));
    for n in 0..3 {
        let p = pollster::block_on(
            tuner
                .live()
                .unwrap()
                .background_guide_step(&Ctx::new(1), &[]),
        )
        .unwrap();
        println!(
            "step {}: {} of {} read {}",
            n + 1,
            p.done,
            p.total,
            p.events_read
        );
    }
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
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.persist_to(&dir);
    a.open_tab(tv_app::nav::Destination::Live.index());
    for _ in 0..600 {
        a.step(1.0 / 60.0);
        if a.live_view()
            .is_some_and(|v| !v.loading && v.model.rows_missing_guide(0, 12, 1).is_empty())
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let v = a.live_view().unwrap();
    let with = v
        .model
        .channels()
        .iter()
        .filter(|c| !c.events.is_empty())
        .count();
    println!("rows with events: {with} of {}", v.model.count());
    let first = v
        .model
        .channels()
        .iter()
        .position(|c| !c.events.is_empty())
        .unwrap_or(0);
    for c in v.model.channels().iter().skip(first).take(8) {
        println!("  {} {}: {} events", c.number, c.name, c.events.len());
    }
    a.live_view_mut().unwrap().model.jump_to_row(first);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for _ in 0..10 {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(&mut st, 1280.0, 720.0);
        a.step(1.0 / 60.0);
    }
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(&mut st, 1280.0, 720.0);
    st.r.render(&p).unwrap();
    let (w, h, rgba) = st.r.read_rgba().unwrap();
    glass_bench_render::image_out::write_png(
        &std::path::Path::new(&shots).join("real_guide_1280x720.png"),
        w,
        h,
        &rgba,
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(dir);
}
