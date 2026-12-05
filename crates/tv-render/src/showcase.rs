use crate::{Color, Painter, Rect, Renderer, TextAlign, TextStyle};

fn tv_core_placeholder() -> (Color, Color) {
    (Color::hex(0x2c3a52), Color::hex(0x4a3a62))
}

pub fn checker_texture(w: u32, h: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let r = (40.0 + 180.0 * fx) as u8;
            let g = (60.0 + 120.0 * fy) as u8;
            let b = (200.0 - 120.0 * fx) as u8;
            let stripe = ((x / 16 + y / 16) % 2 == 0) as u8 * 18;
            v.extend_from_slice(&[r.saturating_add(stripe), g.saturating_add(stripe), b, 255]);
        }
    }
    v
}

pub fn showcase(r: &mut Renderer, w: f32, h: f32) -> Painter {
    let tex = r.create_texture(64, 64, &checker_texture(64, 64));
    let mut p = Painter::new(w, h);
    let k = w / 1920.0;
    p.push_scale_about(0.0, 0.0, k);
    p.gradient(
        Rect::new(0.0, 0.0, 1920.0, 1080.0),
        0.0,
        Color::hex(0x0b1020),
        Color::hex(0x2a1740),
        135.0,
    );
    p.image(
        tex,
        Rect::new(0.0, 0.0, 1920.0, 640.0),
        0.0,
        Rect::new(0.0, 0.0, 1.0, 1.0),
        Color::WHITE,
    );
    p.snapshot_backdrop();
    p.fill(
        Rect::new(0.0, 0.0, 1920.0, 1080.0),
        0.0,
        Color::new(0.0, 0.0, 0.0, 0.0),
    );
    p.blurred_backdrop(Rect::new(80.0, 120.0, 700.0, 300.0), 28.0, 1.0);
    p.fill(
        Rect::new(80.0, 120.0, 700.0, 300.0),
        28.0,
        Color::new(1.0, 1.0, 1.0, 0.08),
    );
    p.ring(
        Rect::new(80.0, 120.0, 700.0, 300.0),
        28.0,
        2.0,
        Color::new(1.0, 1.0, 1.0, 0.25),
    );
    p.shadow(
        Rect::new(900.0, 160.0, 240.0, 360.0),
        20.0,
        60.0,
        Color::new(0.0, 0.0, 0.0, 0.7),
        0.0,
        24.0,
    );
    p.glow(
        Rect::new(900.0, 160.0, 240.0, 360.0),
        20.0,
        50.0,
        Color::new(0.3, 0.6, 1.0, 0.6),
    );
    p.image(
        tex,
        Rect::new(900.0, 160.0, 240.0, 360.0),
        20.0,
        Rect::new(0.0, 0.0, 1.0, 1.0),
        Color::WHITE,
    );
    p.shine(
        Rect::new(900.0, 160.0, 240.0, 360.0),
        20.0,
        0.5,
        Color::new(1.0, 1.0, 1.0, 0.5),
    );
    let (pa, pb) = tv_core_placeholder();
    p.gradient(Rect::new(1240.0, 160.0, 240.0, 360.0), 20.0, pa, pb, 160.0);
    p.text(
        1240.0,
        230.0,
        "E",
        TextStyle::new(120.0, 700, Color::new(0.95, 0.93, 0.9, 0.22))
            .width(240.0)
            .align(TextAlign::Center),
    );
    p.radial(
        Rect::new(1540.0, 160.0, 300.0, 300.0),
        150.0,
        Color::new(1.0, 0.7, 0.2, 0.9),
        Color::new(1.0, 0.7, 0.2, 0.0),
    );
    p.push_clip(Rect::new(100.0, 560.0, 500.0, 120.0));
    p.fill(
        Rect::new(100.0, 560.0, 900.0, 120.0),
        16.0,
        Color::hex(0x3b82f6),
    );
    p.pop_clip();
    p.text(
        110.0,
        150.0,
        "Evening Orchestra",
        TextStyle::new(64.0, 700, Color::WHITE),
    );
    p.text(
        110.0,
        240.0,
        "A quiet drama about a conductor who returns to her home town.",
        TextStyle::new(28.0, 400, Color::new(1.0, 1.0, 1.0, 0.8))
            .width(560.0)
            .lines(0),
    );
    p.text(
        110.0,
        720.0,
        "Centered label",
        TextStyle::new(32.0, 500, Color::WHITE)
            .width(500.0)
            .align(TextAlign::Center),
    );
    p.pop_transform();
    p
}
