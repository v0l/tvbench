use std::path::PathBuf;
use std::sync::Arc;

use glass_bench_render::aa::{aa_scene, crop_zoom, measure, reference_frame, render_frame};
use glass_bench_render::image_out::write_png;
use glass_bench_render::{Gpu, Renderer};

struct Config {
    name: &'static str,
    mipmaps: bool,
    msaa: u32,
    quality: Option<glass_bench_render::Quality>,
}

const CONFIGS: [Config; 5] = [
    Config {
        name: "before (no mips, no msaa)",
        mipmaps: false,
        msaa: 1,
        quality: None,
    },
    Config {
        name: "mips",
        mipmaps: true,
        msaa: 1,
        quality: None,
    },
    Config {
        name: "mips + msaa 4x",
        mipmaps: true,
        msaa: 4,
        quality: None,
    },
    Config {
        name: "quality medium",
        mipmaps: true,
        msaa: 0,
        quality: Some(glass_bench_render::Quality::Medium),
    },
    Config {
        name: "quality low",
        mipmaps: true,
        msaa: 0,
        quality: Some(glass_bench_render::Quality::Low),
    },
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let w: u32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(960);
    let h = w * 9 / 16;
    let crops = args.get(2).map(PathBuf::from);
    let gpu = Arc::new(Gpu::headless().unwrap());
    eprintln!("adapter: {}", gpu.adapter_name());
    println!("size {w}x{h}, reference {}x{} box filtered", w * 4, h * 4);
    let mut table: Vec<(String, Vec<glass_bench_render::aa::ClassError>)> = Vec::new();
    for c in &CONFIGS {
        let mut r = Renderer::new(gpu.clone()).unwrap();
        r.mipmaps = c.mipmaps;
        r.msaa_override = (c.msaa > 0).then_some(c.msaa);
        if let Some(q) = c.quality {
            r.quality = q;
        }
        table.push((c.name.to_string(), measure(&mut r, w, h)));
        let scene = aa_scene(&mut r, w as f32, h as f32);
        r.render(&scene.painter).unwrap();
        let started = std::time::Instant::now();
        for _ in 0..20 {
            r.render(&scene.painter).unwrap();
            let _ = r.read_rgba().unwrap();
        }
        eprintln!(
            "{}: {:.1} ms per frame on this software rasteriser, not a Pi number",
            c.name,
            started.elapsed().as_secs_f64() * 50.0
        );
        if let Some(dir) = &crops {
            let f = render_frame(&mut r, w, h);
            let tag = c.name.split(' ').next().unwrap_or("x");
            let tag = if c.msaa > 1 { "msaa" } else { tag };
            write_png(&dir.join(format!("{tag}_{w}.png")), f.w, f.h, &f.rgba).unwrap();
            let k = w as f32 / 1920.0;
            let at = |v: f32| (v * k) as u32;
            for (name, x, y, cw, ch) in [
                ("text", 1260.0, 505.0, 300.0, 80.0),
                ("poster", 60.0, 340.0, 200.0, 100.0),
                ("ring", 1260.0, 60.0, 120.0, 80.0),
                ("card", 60.0, 60.0, 120.0, 80.0),
            ] {
                let c = crop_zoom(&f, at(x), at(y), at(cw), at(ch), 4);
                write_png(
                    &dir.join(format!("crop_{name}_{tag}_{w}.png")),
                    c.w,
                    c.h,
                    &c.rgba,
                )
                .unwrap();
            }
            if c.mipmaps && c.msaa == 1 {
                let want = reference_frame(&mut r, w, h);
                write_png(
                    &dir.join(format!("reference_{w}.png")),
                    want.w,
                    want.h,
                    &want.rgba,
                )
                .unwrap();
                let k = w as f32 / 1920.0;
                let c = crop_zoom(
                    &want,
                    (1260.0 * k) as u32,
                    (505.0 * k) as u32,
                    (300.0 * k) as u32,
                    (80.0 * k) as u32,
                    4,
                );
                write_png(
                    &dir.join(format!("crop_text_reference_{w}.png")),
                    c.w,
                    c.h,
                    &c.rgba,
                )
                .unwrap();
                let _ = aa_scene(&mut r, 16.0, 9.0);
            }
        }
    }
    print!("| class |");
    for (n, _) in &table {
        print!(" {n} edge / region MAE |");
    }
    println!(" edge pixels |");
    print!("|---|");
    for _ in &table {
        print!("---|");
    }
    println!("---|");
    for (i, class) in glass_bench_render::aa::CLASSES.iter().enumerate() {
        print!("| {class} |");
        for (_, rows) in &table {
            print!(" {:.2} / {:.2} |", rows[i].edge_mae, rows[i].region_mae);
        }
        println!(" {} |", table[0].1[i].edge_pixels);
    }
}
