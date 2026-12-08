use std::path::PathBuf;
use std::sync::Arc;

use glass_bench_render::image_out::write_png;
use glass_bench_render::showcase::showcase;
use glass_bench_render::{Gpu, Renderer};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let w: f32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1920.0);
    let h: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1080.0);
    let out = PathBuf::from(args.get(3).cloned().unwrap_or("out/showcase.png".into()));
    let gpu = Arc::new(Gpu::headless().unwrap());
    eprintln!("adapter: {}", gpu.adapter_name());
    let mut r = Renderer::new(gpu).unwrap();
    let p = showcase(&mut r, w, h);
    r.render(&p).unwrap();
    let (pw, ph, rgba) = r.read_rgba().unwrap();
    write_png(&out, pw, ph, &rgba).unwrap();
    eprintln!("{:?}", r.stats);
}
