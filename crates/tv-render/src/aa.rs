use crate::frames::{Frame, downscale};
use crate::{Color, Painter, Rect, Renderer, TextAlign, TextStyle};

pub const CLASSES: [&str; 9] = [
    "card edges",
    "hero gradient",
    "focus ring",
    "focus glow",
    "poster 2x minified",
    "poster 4x minified",
    "icons",
    "text",
    "blur panel",
];

pub struct AaScene {
    pub painter: Painter,
    pub regions: Vec<(&'static str, Rect)>,
}

pub fn stripe_texture(w: u32, h: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let line = (x / 2 + y / 3) % 2 == 0;
            let base = if line { 235u8 } else { 25u8 };
            let tint = ((x * 255) / w) as u8;
            v.extend_from_slice(&[base, base / 2 + tint / 4, 255 - tint / 2, 255]);
        }
    }
    v
}

pub fn aa_scene(r: &mut Renderer, w: f32, h: f32) -> AaScene {
    let tex = r.create_texture(480, 720, &stripe_texture(480, 720));
    let mut p = Painter::new(w, h);
    let k = w / 1920.0;
    p.push_scale_about(0.0, 0.0, k);
    let mut regions: Vec<(&'static str, Rect)> = Vec::new();
    let bg = Color::hex(0x10141f);
    p.fill(Rect::new(0.0, 0.0, 1920.0, 1080.0), 0.0, bg);

    let cards = Rect::new(40.0, 40.0, 560.0, 240.0);
    for i in 0..3 {
        let x = 60.0 + i as f32 * 180.0;
        p.fill(
            Rect::new(x, 60.0, 160.0, 200.0),
            22.0 + i as f32 * 4.0,
            Color::hex(0xe8ecf4),
        );
    }
    regions.push(("card edges", cards));

    let hero = Rect::new(640.0, 40.0, 560.0, 240.0);
    p.gradient(
        Rect::new(660.0, 60.0, 520.0, 200.0),
        30.0,
        Color::hex(0x3b82f6),
        Color::hex(0xf97316),
        20.0,
    );
    regions.push(("hero gradient", hero));

    let ring = Rect::new(1240.0, 40.0, 300.0, 240.0);
    p.ring(
        Rect::new(1260.0, 60.0, 260.0, 200.0),
        24.0,
        4.0,
        Color::WHITE,
    );
    p.ring(
        Rect::new(1275.0, 75.0, 230.0, 170.0),
        14.0,
        2.0,
        Color::hex(0xffd166),
    );
    regions.push(("focus ring", ring));

    let glow = Rect::new(1580.0, 40.0, 300.0, 240.0);
    p.glow(
        Rect::new(1620.0, 90.0, 220.0, 140.0),
        20.0,
        40.0,
        Color::new(0.3, 0.6, 1.0, 0.8),
    );
    p.shadow(
        Rect::new(1620.0, 90.0, 220.0, 140.0),
        20.0,
        30.0,
        Color::new(0.0, 0.0, 0.0, 0.9),
        0.0,
        12.0,
    );
    p.fill(
        Rect::new(1620.0, 90.0, 220.0, 140.0),
        20.0,
        Color::hex(0x202838),
    );
    regions.push(("focus glow", glow));

    let uv = Rect::new(0.0, 0.0, 1.0, 1.0);
    let post2 = Rect::new(40.0, 320.0, 560.0, 400.0);
    p.image(
        tex,
        Rect::new(60.0, 340.0, 190.0, 285.0),
        16.0,
        uv,
        Color::WHITE,
    );
    p.image(
        tex,
        Rect::new(330.0, 340.0, 190.0, 285.0),
        16.0,
        uv,
        Color::WHITE,
    );
    regions.push(("poster 2x minified", post2));

    let post4 = Rect::new(640.0, 320.0, 560.0, 400.0);
    for i in 0..4 {
        p.image(
            tex,
            Rect::new(660.0 + i as f32 * 135.0, 340.0, 107.0, 160.0),
            12.0,
            uv,
            Color::WHITE,
        );
    }
    regions.push(("poster 4x minified", post4));

    let icons = Rect::new(1240.0, 320.0, 640.0, 160.0);
    for i in 0..6 {
        let x = 1260.0 + i as f32 * 100.0;
        p.fill(Rect::new(x, 340.0, 56.0, 56.0), 28.0, Color::hex(0xe8ecf4));
        p.ring(
            Rect::new(x + 4.0, 420.0, 48.0, 48.0),
            10.0,
            3.0,
            Color::WHITE,
        );
    }
    regions.push(("icons", icons));

    let text = Rect::new(1240.0, 500.0, 640.0, 220.0);
    p.text(
        1260.0,
        510.0,
        "Evening Orchestra",
        TextStyle::new(48.0, 700, Color::WHITE),
    );
    p.text(
        1260.0,
        580.0,
        "A quiet drama about a conductor who returns home.",
        TextStyle::new(24.0, 400, Color::new(1.0, 1.0, 1.0, 0.85))
            .width(600.0)
            .lines(0),
    );
    p.text(
        1260.0,
        660.0,
        "S1 E4  42 min  2019",
        TextStyle::new(20.0, 500, Color::new(1.0, 1.0, 1.0, 0.7))
            .width(600.0)
            .align(TextAlign::Left),
    );
    regions.push(("text", text));

    let panel = Rect::new(40.0, 780.0, 900.0, 260.0);
    p.image(
        tex,
        Rect::new(0.0, 760.0, 960.0, 320.0),
        0.0,
        Rect::new(0.0, 0.0, 1.0, 0.5),
        Color::WHITE,
    );
    p.snapshot_backdrop();
    p.fill(
        Rect::new(0.0, 0.0, 1920.0, 1080.0),
        0.0,
        Color::new(0.0, 0.0, 0.0, 0.0),
    );
    p.blurred_backdrop(Rect::new(80.0, 800.0, 820.0, 200.0), 32.0, 1.0);
    p.fill(
        Rect::new(80.0, 800.0, 820.0, 200.0),
        32.0,
        Color::new(1.0, 1.0, 1.0, 0.1),
    );
    p.ring(
        Rect::new(80.0, 800.0, 820.0, 200.0),
        32.0,
        2.0,
        Color::new(1.0, 1.0, 1.0, 0.3),
    );
    regions.push(("blur panel", panel));

    p.pop_transform();
    AaScene {
        painter: p,
        regions,
    }
}

const SUPERSAMPLE: u32 = 4;
const EDGE_STEP: i32 = 6;

#[derive(Clone, Copy, Debug)]
pub struct ClassError {
    pub name: &'static str,
    pub edge_pixels: usize,
    pub edge_mae: f64,
    pub region_mae: f64,
}

pub fn render_frame(r: &mut Renderer, w: u32, h: u32) -> Frame {
    let scene = aa_scene(r, w as f32, h as f32);
    r.render(&scene.painter).unwrap();
    let (fw, fh, rgba) = r.read_rgba().unwrap();
    Frame { w: fw, h: fh, rgba }
}

pub fn reference_frame(r: &mut Renderer, w: u32, h: u32) -> Frame {
    let saved = (r.mipmaps, r.msaa_override);
    r.mipmaps = true;
    r.msaa_override = Some(1);
    let big = render_frame(r, w * SUPERSAMPLE, h * SUPERSAMPLE);
    r.mipmaps = saved.0;
    r.msaa_override = saved.1;
    downscale(&big, w)
}

fn is_edge(f: &Frame, x: u32, y: u32) -> bool {
    let at = |x: i32, y: i32| {
        let x = x.clamp(0, f.w as i32 - 1) as u32;
        let y = y.clamp(0, f.h as i32 - 1) as u32;
        let i = ((y * f.w + x) * 4) as usize;
        [f.rgba[i] as i32, f.rgba[i + 1] as i32, f.rgba[i + 2] as i32]
    };
    let c = at(x as i32, y as i32);
    [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| {
        let n = at(x as i32 + dx, y as i32 + dy);
        (0..3).any(|k| (c[k] - n[k]).abs() > EDGE_STEP)
    })
}

pub fn class_errors(
    got: &Frame,
    want: &Frame,
    regions: &[(&'static str, Rect)],
) -> Vec<ClassError> {
    class_errors_scaled(got, want, regions, got.w as f32 / 1920.0)
}

pub fn class_errors_scaled(
    got: &Frame,
    want: &Frame,
    regions: &[(&'static str, Rect)],
    k: f32,
) -> Vec<ClassError> {
    regions
        .iter()
        .map(|(name, rect)| {
            let x0 = (rect.x * k).floor().max(0.0) as u32;
            let y0 = (rect.y * k).floor().max(0.0) as u32;
            let x1 = (((rect.x + rect.w) * k).ceil() as u32).min(got.w);
            let y1 = (((rect.y + rect.h) * k).ceil() as u32).min(got.h);
            let mut edge_sum = 0u64;
            let mut edge_n = 0usize;
            let mut all_sum = 0u64;
            let mut all_n = 0u64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * got.w + x) * 4) as usize;
                    let d: u64 = (0..3)
                        .map(|c| got.rgba[i + c].abs_diff(want.rgba[i + c]) as u64)
                        .sum();
                    all_sum += d;
                    all_n += 3;
                    if is_edge(want, x, y) {
                        edge_sum += d;
                        edge_n += 3;
                    }
                }
            }
            ClassError {
                name,
                edge_pixels: edge_n / 3,
                edge_mae: edge_sum as f64 / edge_n.max(1) as f64,
                region_mae: all_sum as f64 / all_n.max(1) as f64,
            }
        })
        .collect()
}

pub fn text_scene(k: f32, size: f32, text: &str, dx: f32, dy: f32) -> Painter {
    let mut p = Painter::new(640.0 * k, 120.0 * k);
    p.push_scale_about(0.0, 0.0, k);
    p.fill(Rect::new(0.0, 0.0, 640.0, 120.0), 0.0, Color::hex(0x10141f));
    p.text(
        20.0 + dx,
        30.0 + dy,
        text,
        TextStyle::new(size, 500, Color::WHITE),
    );
    p.pop_transform();
    p
}

fn shifted(f: &Frame, sx: i32, sy: i32) -> Frame {
    let mut rgba = Vec::with_capacity(f.rgba.len());
    for y in 0..f.h as i32 {
        for x in 0..f.w as i32 {
            let xx = (x - sx).clamp(0, f.w as i32 - 1) as u32;
            let yy = (y - sy).clamp(0, f.h as i32 - 1) as u32;
            let i = ((yy * f.w + xx) * 4) as usize;
            rgba.extend_from_slice(&f.rgba[i..i + 4]);
        }
    }
    Frame {
        w: f.w,
        h: f.h,
        rgba,
    }
}

pub struct TextError {
    pub edge_mae: f64,
    pub region_mae: f64,
    pub aligned_edge_mae: f64,
    pub aligned_region_mae: f64,
    pub best_shift: (i32, i32),
}

pub fn text_error_aligned(
    r: &mut Renderer,
    k: f32,
    size: f32,
    text: &str,
    dx: f32,
    dy: f32,
) -> TextError {
    let render = |r: &mut Renderer, scale: f32| {
        r.render(&text_scene(scale, size, text, dx, dy)).unwrap();
        let (w, h, rgba) = r.read_rgba().unwrap();
        Frame { w, h, rgba }
    };
    let got = render(r, k);
    let big = render(r, k * SUPERSAMPLE as f32);
    let region = Rect::new(0.0, 0.0, 640.0, 120.0);
    let score = |sx: i32, sy: i32| {
        let want = downscale(&shifted(&big, sx, sy), got.w);
        let e = class_errors_scaled(&got, &want, &[("text", region)], k);
        (e[0].edge_mae, e[0].region_mae)
    };
    let plain = score(0, 0);
    let mut best = (plain, (0, 0));
    for sy in -4..=4 {
        for sx in -1..=1 {
            let s = score(sx, sy);
            if s.0 < best.0.0 {
                best = (s, (sx, sy));
            }
        }
    }
    TextError {
        edge_mae: plain.0,
        region_mae: plain.1,
        aligned_edge_mae: best.0.0,
        aligned_region_mae: best.0.1,
        best_shift: best.1,
    }
}

pub fn text_error(r: &mut Renderer, k: f32, size: f32, text: &str, dx: f32, dy: f32) -> (f64, f64) {
    let render = |r: &mut Renderer, scale: f32| {
        r.render(&text_scene(scale, size, text, dx, dy)).unwrap();
        let (w, h, rgba) = r.read_rgba().unwrap();
        Frame { w, h, rgba }
    };
    let got = render(r, k);
    let big = render(r, k * SUPERSAMPLE as f32);
    let want = downscale(&big, got.w);
    let region = Rect::new(0.0, 0.0, 640.0, 120.0);
    let e = class_errors_scaled(&got, &want, &[("text", region)], k);
    (e[0].edge_mae, e[0].region_mae)
}

pub fn crop_zoom(f: &Frame, x: u32, y: u32, w: u32, h: u32, zoom: u32) -> Frame {
    let w = w.min(f.w.saturating_sub(x));
    let h = h.min(f.h.saturating_sub(y));
    let mut rgba = Vec::with_capacity((w * h * zoom * zoom * 4) as usize);
    for yy in 0..h * zoom {
        for xx in 0..w * zoom {
            let i = (((y + yy / zoom) * f.w + x + xx / zoom) * 4) as usize;
            rgba.extend_from_slice(&f.rgba[i..i + 4]);
        }
    }
    Frame {
        w: w * zoom,
        h: h * zoom,
        rgba,
    }
}

pub fn measure(r: &mut Renderer, w: u32, h: u32) -> Vec<ClassError> {
    let want = reference_frame(r, w, h);
    let scene = aa_scene(r, w as f32, h as f32);
    r.render(&scene.painter).unwrap();
    let (fw, fh, rgba) = r.read_rgba().unwrap();
    let got = Frame { w: fw, h: fh, rgba };
    class_errors(&got, &want, &scene.regions)
}
