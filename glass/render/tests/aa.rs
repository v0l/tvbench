use std::sync::Arc;

use glass_bench_render::aa::{CLASSES, ClassError, measure, render_frame};
use glass_bench_render::image_out::diff;
use glass_bench_render::{Color, Gpu, Painter, Rect, Renderer, TextStyle};

fn renderer(gpu: &Arc<Gpu>, mipmaps: bool, msaa: u32) -> Renderer {
    let mut r = Renderer::new(gpu.clone()).unwrap();
    r.mipmaps = mipmaps;
    r.msaa_override = Some(msaa);
    r
}

fn class<'a>(rows: &'a [ClassError], name: &str) -> &'a ClassError {
    let i = CLASSES.iter().position(|c| *c == name).unwrap();
    &rows[i]
}

const W: u32 = 960;
const H: u32 = 540;

const POSTER_2X_MIPS_EDGE_MAE_MAX: f64 = 3.0;
const POSTER_4X_MIPS_EDGE_MAE_MAX: f64 = 1.2;
const MIP_GAIN_MIN: f64 = 2.0;
const TEXT_ALIGNED_EDGE_MAE_MAX: f64 = 6.5;
#[cfg(not(windows))]
const TEXT_ALIGNED_REGION_MAE_MAX: f64 = 0.35;

#[test]
fn minified_posters_match_the_supersampled_reference_with_mips() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let without = measure(&mut renderer(&gpu, false, 1), W, H);
    let with = measure(&mut renderer(&gpu, true, 1), W, H);
    for (name, max) in [
        ("poster 2x minified", POSTER_2X_MIPS_EDGE_MAE_MAX),
        ("poster 4x minified", POSTER_4X_MIPS_EDGE_MAE_MAX),
    ] {
        let a = class(&without, name).edge_mae;
        let b = class(&with, name).edge_mae;
        eprintln!("{name}: without mips {a:.2}, with mips {b:.2}");
        assert!(b <= max, "{name} with mips {b:.2} above {max}");
        assert!(
            a >= b * MIP_GAIN_MIN,
            "{name}: {a:.2} is not worse than {b:.2}"
        );
    }
}

#[test]
fn msaa_does_not_move_geometry() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let flat = render_frame(&mut renderer(&gpu, true, 1), W, H);
    let msaa = render_frame(&mut renderer(&gpu, true, 4), W, H);
    let d = diff(&flat.rgba, &msaa.rgba, 0);
    eprintln!("msaa vs flat {d:?}");
    assert!(d.mean_abs < 0.5, "{d:?}");
    let big = diff(&flat.rgba, &msaa.rgba, 48);
    assert!(big.bad_fraction < 0.001, "{big:?}");
}

#[cfg(not(windows))]
#[test]
fn text_stems_are_not_hinted_to_whole_pixels() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut r = renderer(&gpu, true, 1);
    for (k, size) in [(1.0, 28.0), (1.5, 28.0), (2.0, 20.0)] {
        let e =
            glass_bench_render::aa::text_error_aligned(&mut r, k, size, "Connect to network to", 0.0, 0.0);
        eprintln!(
            "scale {k} size {size}: aligned edge {:.2} region {:.2}",
            e.aligned_edge_mae, e.aligned_region_mae
        );
        assert!(
            e.aligned_edge_mae < TEXT_ALIGNED_EDGE_MAE_MAX,
            "{}",
            e.aligned_edge_mae
        );
        assert!(
            e.aligned_region_mae < TEXT_ALIGNED_REGION_MAE_MAX,
            "{}",
            e.aligned_region_mae
        );
    }
}

#[test]
fn edge_anti_aliasing_does_not_depend_on_the_quality_level() {
    use glass_bench_render::Quality;
    let samples = Quality::High.msaa_samples();
    assert_eq!(Quality::Medium.msaa_samples(), samples);
    assert_eq!(Quality::Low.msaa_samples(), samples);
    let gpu = Arc::new(Gpu::headless().unwrap());
    for q in [Quality::High, Quality::Medium, Quality::Low] {
        let mut r = Renderer::new(gpu.clone()).unwrap();
        r.quality = q;
        let rows = measure(&mut r, W, H);
        for (name, max) in [
            ("card edges", 1.0),
            ("focus ring", 1.0),
            ("icons", 1.5),
            ("poster 2x minified", POSTER_2X_MIPS_EDGE_MAE_MAX),
            ("poster 4x minified", POSTER_4X_MIPS_EDGE_MAE_MAX),
        ] {
            let e = class(&rows, name).edge_mae;
            eprintln!("{q:?} {name}: edge {e:.2}");
            assert!(e <= max, "{q:?} {name} edge error {e:.2} above {max}");
        }
        let t =
            glass_bench_render::aa::text_error_aligned(&mut r, 1.0, 28.0, "Connect to network", 0.0, 0.0);
        eprintln!("{q:?} text aligned edge {:.2}", t.aligned_edge_mae);
        assert!(t.aligned_edge_mae < TEXT_ALIGNED_EDGE_MAE_MAX);
    }
}

#[test]
fn white_text_has_grey_edges_with_no_colour_fringe() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    for msaa in [1, 4] {
        let mut r = renderer(&gpu, true, msaa);
        let mut p = Painter::new(640.0, 200.0);
        p.fill(Rect::new(0.0, 0.0, 640.0, 200.0), 0.0, Color::BLACK);
        p.text(
            20.0,
            40.0,
            "Connect to the network",
            TextStyle::new(40.0, 700, Color::WHITE),
        );
        r.render(&p).unwrap();
        let (_, _, rgba) = r.read_rgba().unwrap();
        let mut edge = 0;
        let mut worst = 0u8;
        for px in rgba.chunks(4) {
            let hi = px[0].max(px[1]).max(px[2]);
            let lo = px[0].min(px[1]).min(px[2]);
            if hi > 20 && hi < 235 {
                edge += 1;
                worst = worst.max(hi - lo);
            }
        }
        eprintln!("msaa {msaa}: {edge} edge pixels, worst channel spread {worst}");
        assert!(edge > 200);
        assert!(worst <= 2, "colour fringe {worst}");
    }
}
