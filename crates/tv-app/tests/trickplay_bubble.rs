use std::sync::Arc;

use glass_bench_core::geom::{Color, Rect};
use glass_bench_render::{Gpu, Painter};
use tv_app::overlay_view::bubble_crop;
use tv_app::stage::Stage;
use tv_app::textures::{DEMO_SHEET_CELLS, demo_cell_colour};
use tv_core::playback::Trickplay;

fn demo_trickplay() -> Trickplay {
    Trickplay {
        sheet_urls: vec!["demo://sheet/0".into()],
        interval_ms: 10_000,
        tile_columns: 10,
        tile_rows: 10,
        thumb_width: DEMO_SHEET_CELLS.2,
        thumb_height: DEMO_SHEET_CELLS.3,
        thumbnail_count: 100,
    }
}

fn load(st: &mut Stage, tp: &Trickplay, t: f64) -> tv_app::overlay_view::Crop {
    for _ in 0..400 {
        st.begin_frame(1.0 / 60.0);
        if let Some(c) = bubble_crop(st, tp, t) {
            return c;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("sheet never loaded");
}

fn render_crop(st: &mut Stage, c: &tv_app::overlay_view::Crop) -> (u32, u32, Vec<u8>) {
    let mut p = Painter::new(c.size.0, c.size.1);
    p.fill(Rect::new(0.0, 0.0, c.size.0, c.size.1), 0.0, Color::BLACK);
    p.image(
        c.tex,
        Rect::new(0.0, 0.0, c.size.0, c.size.1),
        0.0,
        Rect::new(c.uv[0], c.uv[1], c.uv[2] - c.uv[0], c.uv[3] - c.uv[1]),
        Color::WHITE,
    );
    st.r.render(&p).unwrap();
    st.r.read_rgba().unwrap()
}

fn centre(w: u32, h: u32, rgba: &[u8]) -> [u8; 3] {
    let i = (((h / 2) * w + w / 2) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

fn near(a: [u8; 3], b: [u8; 4]) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() < 40)
}

#[test]
fn the_bubble_shows_the_tile_for_the_scrub_time_and_it_is_not_flat() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let tp = demo_trickplay();
    let mut seen = Vec::new();
    for (secs, col, row) in [
        (0.0, 0, 0),
        (25.0, 2, 0),
        (35.0, 3, 0),
        (125.0, 2, 1),
        (730.0, 3, 7),
    ] {
        let c = load(&mut st, &tp, secs);
        assert_eq!(c.size.0 / c.size.1, 32.0 / 18.0);
        let (w, h, rgba) = render_crop(&mut st, &c);
        let got = centre(w, h, &rgba);
        let want = demo_cell_colour(col, row);
        assert!(
            near(got, want),
            "at {secs}s expected cell ({col},{row}) {want:?}, got {got:?}"
        );
        let first = [rgba[0], rgba[1], rgba[2]];
        let distinct = rgba
            .chunks(4)
            .any(|p| (0..3).any(|i| (p[i] as i32 - first[i] as i32).abs() > 6));
        assert!(distinct, "crop at {secs}s is flat");
        seen.push(got);
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 5, "different times must show different tiles");
}

#[test]
fn without_trickplay_the_bubble_has_no_crop() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut tp = demo_trickplay();
    tp.sheet_urls.clear();
    st.begin_frame(0.016);
    assert!(bubble_crop(&mut st, &tp, 30.0).is_none());
    tp.interval_ms = 0;
    assert!(bubble_crop(&mut st, &demo_trickplay_with_zero(tp), 30.0).is_none());
}

fn demo_trickplay_with_zero(mut tp: Trickplay) -> Trickplay {
    tp.interval_ms = 0;
    tp
}
