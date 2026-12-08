use tv_core::geom::{Color, Rect};
use glass_bench_render::Painter;

pub fn icon_color(key: &str) -> Color {
    match key {
        "jellyfin" => Color::hex(0x6b5bd6),
        "emby" => Color::hex(0x3f9b5a),
        "folder" => Color::hex(0xc98a2b),
        "radio" => Color::hex(0xc4503f),
        "dlna" => Color::hex(0x2f8aa0),
        "live" => Color::hex(0xb5469a),
        "plugin" => Color::hex(0x6f7a8a),
        _ => Color::hex(0x4f6f8f),
    }
}

fn triangle(p: &mut Painter, r: Rect, color: Color) {
    let n = 14;
    let step = r.w / n as f32;
    for i in 0..n {
        let k = 1.0 - (i as f32 + 0.5) / n as f32;
        let h = r.h * k;
        p.fill(
            Rect::new(r.x + i as f32 * step, r.y + (r.h - h) * 0.5, step + 0.6, h),
            0.0,
            color,
        );
    }
}

fn bars(p: &mut Painter, r: Rect, color: Color, widths: &[f32]) {
    let n = widths.len() as f32;
    let gap = r.h * 0.12;
    let h = (r.h - gap * (n - 1.0)) / n;
    for (i, w) in widths.iter().enumerate() {
        p.fill(
            Rect::new(r.x, r.y + i as f32 * (h + gap), r.w * w, h),
            h * 0.4,
            color,
        );
    }
}

pub fn draw_glyph(p: &mut Painter, rect: Rect, key: &str, color: Color) {
    let pad = rect.w * 0.24;
    let r = Rect::new(
        rect.x + pad,
        rect.y + pad,
        rect.w - pad * 2.0,
        rect.h - pad * 2.0,
    );
    match key {
        "jellyfin" => triangle(p, r, color),
        "emby" => {
            let t = r.h * 0.2;
            p.fill(Rect::new(r.x, r.y, t, r.h), t * 0.3, color);
            for i in 0..3 {
                let y = r.y + i as f32 * (r.h - t) * 0.5;
                p.fill(Rect::new(r.x, y, r.w, t), t * 0.3, color);
            }
        }
        "dlna" => {
            let c = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            for (i, s) in [1.0f32, 0.66, 0.32].iter().enumerate() {
                let d = r.w * s;
                let ring = Rect::new(c.0 - d * 0.5, c.1 - d * 0.5, d, d);
                if i == 2 {
                    p.fill(ring, d * 0.5, color);
                } else {
                    p.ring(ring, d * 0.5, r.w * 0.09, color);
                }
            }
        }
        "radio" => {
            let body = Rect::new(r.x, r.y + r.h * 0.25, r.w, r.h * 0.75);
            p.ring(body, r.h * 0.12, r.w * 0.09, color);
            let d = body.h * 0.5;
            p.fill(
                Rect::new(
                    body.x + body.w * 0.25 - d * 0.5,
                    body.y + (body.h - d) * 0.5,
                    d,
                    d,
                ),
                d * 0.5,
                color,
            );
            p.fill(
                Rect::new(
                    body.x + body.w * 0.55,
                    body.y + body.h * 0.3,
                    body.w * 0.3,
                    body.h * 0.12,
                ),
                2.0,
                color,
            );
            p.fill(
                Rect::new(
                    body.x + body.w * 0.55,
                    body.y + body.h * 0.58,
                    body.w * 0.3,
                    body.h * 0.12,
                ),
                2.0,
                color,
            );
            p.fill(
                Rect::new(r.x + r.w * 0.55, r.y, r.w * 0.09, r.h * 0.3),
                2.0,
                color,
            );
        }
        "folder" => {
            p.fill(
                Rect::new(r.x, r.y + r.h * 0.1, r.w * 0.42, r.h * 0.3),
                r.h * 0.08,
                color,
            );
            p.fill(
                Rect::new(r.x, r.y + r.h * 0.28, r.w, r.h * 0.68),
                r.h * 0.1,
                color,
            );
        }
        "live" => {
            let d = r.w * 0.78;
            p.fill(Rect::new(r.x, r.y + r.h * 0.22, d, d), d * 0.5, color);
            p.fill(
                Rect::new(r.x + d * 0.62, r.y, r.w * 0.09, r.h * 0.62),
                2.0,
                color,
            );
            p.fill(
                Rect::new(r.x + d * 0.5, r.y, r.w * 0.28, r.h * 0.14),
                r.h * 0.07,
                color,
            );
        }
        "plugin" => bars(p, r, color, &[0.5, 1.0, 0.5]),
        _ => bars(p, r, color, &[1.0, 1.0, 0.6]),
    }
}

pub fn icon_badge(p: &mut Painter, rect: Rect, key: &str) {
    p.fill(rect, rect.h * 0.28, icon_color(key));
    draw_glyph(p, rect, key, Color::WHITE);
}

pub fn skip_glyph(p: &mut Painter, rect: Rect, color: Color) {
    p.fill(rect, rect.h * 0.28, color.alpha(0.18));
    let r = Rect::new(
        rect.x + rect.w * 0.3,
        rect.y + rect.h * 0.3,
        rect.w * 0.4,
        rect.h * 0.4,
    );
    triangle(p, r, color);
    p.fill(
        Rect::new(r.right() + rect.w * 0.04, r.y, rect.w * 0.06, r.h),
        2.0,
        color,
    );
}
