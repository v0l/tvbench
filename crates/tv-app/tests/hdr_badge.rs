use std::sync::Arc;

use tv_app::app::App;
use tv_app::data::{Data, default_registry};
use tv_app::stage::Stage;
use tv_core::colour::VideoRange;
use tv_core::media::{MediaId, MediaKind};
use glass_bench_render::Gpu;

fn demo_id(n: u32) -> MediaId {
    MediaId::new("demo", format!("movie-{n}"))
}

fn runs_after_open(id: &MediaId) -> Vec<String> {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let mut a = App::with_data(Data::new(default_registry()));
    a.wait_loaded();
    a.open_details(id);
    a.settle(1.0);
    st.begin_frame(1.0 / 60.0);
    a.paint(&mut st, 1920.0, 1080.0).text_runs()
}

#[test]
fn details_badge_appears_only_for_a_source_that_is_hdr() {
    let ctx = tv_core::provider::Ctx::default();
    let data = Data::new(default_registry());
    let hdr = data.details_blocking(&ctx, &demo_id(4)).unwrap().item;
    assert_eq!(hdr.kind, MediaKind::Movie);
    assert_eq!(hdr.colour.unwrap().range, VideoRange::Hdr10);
    let sdr = data.details_blocking(&ctx, &demo_id(1)).unwrap().item;
    assert!(sdr.colour.is_none());

    let with = runs_after_open(&demo_id(4));
    assert!(
        with.iter().any(|t| t.contains("HDR10")),
        "HDR10 source shows its badge: {with:?}"
    );
    let without = runs_after_open(&demo_id(1));
    assert!(
        !without.iter().any(|t| t.contains("HDR")),
        "SDR source shows no HDR text: {without:?}"
    );
}
