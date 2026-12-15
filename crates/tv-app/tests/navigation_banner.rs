use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_core::network::{NetworkState, SharedProbe};

const SIZES: [(f32, f32); 9] = [
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
    (5120.0, 1440.0),
    (1080.0, 1920.0),
    (1280.0, 800.0),
    (390.0, 844.0),
];

fn hit(a: &(String, f32, f32, f32, f32), b: &(String, f32, f32, f32, f32)) -> bool {
    a.1 < b.1 + b.3 - 1.0 && b.1 < a.1 + a.3 - 1.0 && a.2 < b.2 + b.4 - 1.0 && b.2 < a.2 + a.4 - 1.0
}

#[test]
fn the_activity_chip_sits_clear_of_the_tabs_and_writes_a_still() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut a = App::stress();
        a.wait_loaded();
        a.env.metadata_view.active = true;
        a.settle(1.0);
        for _ in 0..4 {
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
        }
        st.begin_frame(1.0 / 60.0);
        let painted = a.paint(&mut st, w, h);
        let boxes = painted.text_boxes();
        let chip = boxes
            .iter()
            .find(|b| b.0 == "Fetching details")
            .unwrap_or_else(|| panic!("{w}x{h}: no activity chip text in {boxes:?}"));
        for b in &boxes {
            if b.0 != chip.0 && hit(b, chip) {
                panic!("{w}x{h}: {:?} overlaps the activity chip", b.0);
            }
        }
        if let Ok(dir) = std::env::var("TVBENCH_SHOTS") {
            st.r.render(&painted).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(&dir).join(format!("activity_chip_{w}x{h}.png"));
            glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
    }
}

#[test]
fn the_offline_banner_overlaps_no_text_on_any_top_level_screen() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in SIZES {
        for d in Destination::ALL {
            let mut a = App::stress();
            let mut s = NetworkState::up();
            s.ifaces[0].carrier = false;
            s.ifaces[0].up = false;
            s.addresses.clear();
            s.default_via.clear();
            a.set_network_probe(Box::new(SharedProbe::new(s)));
            a.wait_loaded();
            a.open_tab(d.index());
            a.wait_loaded();
            a.settle(2.0);
            for _ in 0..4 {
                a.settle(0.3);
                st.begin_frame(1.0 / 60.0);
                let _ = a.paint(&mut st, w, h);
            }
            st.begin_frame(1.0 / 60.0);
            let painted = a.paint(&mut st, w, h);
            if let Ok(dir) = std::env::var("TVBENCH_SHOTS") {
                st.r.render(&painted).unwrap();
                let (fw, fh, rgba) = st.r.read_rgba().unwrap();
                let path =
                    std::path::Path::new(&dir).join(format!("offline_{}_{w}x{h}.png", d.name()));
                glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
            }
            let boxes = painted.text_boxes();
            let Some(banner) = a.banner_rect() else {
                continue;
            };
            let lay = tv_app::layout::Layout::new(w, h, 0);
            let k = lay.scale;
            let mine: Vec<_> = boxes
                .iter()
                .filter(|b| b.0.starts_with("No network"))
                .collect();
            assert!(!mine.is_empty(), "{} {w}x{h}", d.name());
            for b in &boxes {
                if b.0.starts_with("No network") || b.2 > (banner.bottom() + 40.0) * k {
                    continue;
                }
                for m in &mine {
                    assert!(
                        !hit(b, m),
                        "{} {w}x{h}: {:?} overlaps the banner",
                        d.name(),
                        b.0
                    );
                }
            }
        }
    }
}
