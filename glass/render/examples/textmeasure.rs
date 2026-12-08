use std::path::PathBuf;
use std::sync::Arc;

use glass_bench_render::aa::{crop_zoom, text_error_aligned, text_scene};
use glass_bench_render::frames::{Frame, downscale};
use glass_bench_render::image_out::write_png;
use glass_bench_render::{Gpu, Renderer};

fn main() {
    let crops = std::env::args().nth(1).map(PathBuf::from);
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut r = Renderer::new(gpu).unwrap();
    println!(
        "| scale | size | origin offset | edge MAE | aligned edge MAE | best shift (4x px) | region MAE |"
    );
    println!("|---|---|---|---|---|---|---|");
    for k in [1.0f32, 1.5, 2.0] {
        for size in [20.0f32, 28.0, 40.0] {
            for (dx, dy) in [(0.0, 0.0), (0.37, 0.21)] {
                let e = text_error_aligned(&mut r, k, size, "Connect to network to", dx, dy);
                println!(
                    "| {k} | {size} | {dx},{dy} | {:.2} | {:.2} | {:?} | {:.2} |",
                    e.edge_mae, e.aligned_edge_mae, e.best_shift, e.aligned_region_mae
                );
            }
        }
    }
    if let Some(dir) = crops {
        for k in [1.0f32, 2.0] {
            r.render(&text_scene(k, 28.0, "twork to", 0.0, 0.0))
                .unwrap();
            let (w, h, rgba) = r.read_rgba().unwrap();
            let f = Frame { w, h, rgba };
            r.render(&text_scene(k * 4.0, 28.0, "twork to", 0.0, 0.0))
                .unwrap();
            let (w, h, rgba) = r.read_rgba().unwrap();
            let want = downscale(&Frame { w, h, rgba }, f.w);
            let at = |v: f32| (v * k) as u32;
            for (name, fr) in [("got", &f), ("reference", &want)] {
                let c = crop_zoom(fr, at(15.0), at(25.0), at(130.0), at(40.0), 4);
                write_png(
                    &dir.join(format!("twork_{name}_{k}x.png")),
                    c.w,
                    c.h,
                    &c.rgba,
                )
                .unwrap();
            }
            let c = crop_zoom(&f, at(15.0), at(25.0), at(130.0), at(40.0), 1);
            write_png(&dir.join(format!("twork_real_{k}x.png")), c.w, c.h, &c.rgba).unwrap();
        }
    }
}
