use std::path::PathBuf;
use std::sync::Arc;

use glass_bench_render::image_out::{diff, read_png, write_png};
use glass_bench_render::showcase::showcase;
use glass_bench_render::{Gpu, Renderer};

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn render(r: &mut Renderer, w: f32, h: f32) -> Vec<u8> {
    let p = showcase(r, w, h);
    r.render(&p).unwrap();
    r.read_rgba().unwrap().2
}

fn renderer() -> Renderer {
    Renderer::new(Arc::new(Gpu::headless().unwrap())).unwrap()
}

const SELF_TOLERANCE: u8 = 0;
const GOLDEN_TOLERANCE: u8 = 3;
const GOLDEN_BAD_FRACTION: f64 = 0.0005;

#[test]
fn same_scene_twice_is_identical() {
    let mut r = renderer();
    let a = render(&mut r, 640.0, 360.0);
    let b = render(&mut r, 640.0, 360.0);
    let d = diff(&a, &b, 0);
    eprintln!("self spread {d:?}");
    assert!(d.max_channel == SELF_TOLERANCE, "{d:?}");
}

#[test]
fn two_renderers_agree() {
    let mut r1 = renderer();
    let mut r2 = renderer();
    let a = render(&mut r1, 640.0, 360.0);
    let b = render(&mut r2, 640.0, 360.0);
    let d = diff(&a, &b, 0);
    eprintln!("cross renderer spread {d:?}");
    assert!(d.max_channel == SELF_TOLERANCE, "{d:?}");
}

#[test]
fn showcase_matches_golden() {
    let mut r = renderer();
    let (w, h) = (640u32, 360u32);
    let got = render(&mut r, w as f32, h as f32);
    let path = golden_dir().join("showcase_640x360.png");
    if std::env::var("GLASS_BENCH_BLESS").is_ok() || !path.exists() {
        write_png(&path, w, h, &got).unwrap();
        return;
    }
    let (gw, gh, want) = read_png(&path).unwrap();
    assert_eq!((gw, gh), (w, h));
    let d = diff(&got, &want, GOLDEN_TOLERANCE);
    eprintln!("golden spread {d:?}");
    assert!(d.bad_fraction <= GOLDEN_BAD_FRACTION, "{d:?}");
}

#[test]
fn showcase_has_expected_pixels() {
    let mut r = renderer();
    let (w, h) = (640u32, 360u32);
    let got = render(&mut r, w as f32, h as f32);
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [got[i], got[i + 1], got[i + 2], got[i + 3]]
    };
    let k = w as f32 / 1920.0;
    let paper = px((1360.0 * k) as u32, (340.0 * k) as u32);
    assert!(paper[2] > paper[0] && paper[3] == 255);
    let clip_edge_in = px((596.0 * k) as u32, (665.0 * k) as u32);
    let clip_edge_out = px((604.0 * k) as u32, (665.0 * k) as u32);
    assert!(clip_edge_in[2] > 200);
    assert!(clip_edge_out[2] < 100);
    let outside_clip = px((900.0 * k) as u32, (600.0 * k) as u32);
    let inside_clip = px((300.0 * k) as u32, (600.0 * k) as u32);
    assert_ne!(outside_clip, inside_clip);
    assert!(inside_clip[2] > 200 && inside_clip[0] < 100);
}
