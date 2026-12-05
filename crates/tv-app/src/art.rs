use tv_core::geom::Color;

pub struct Art {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub accent: Color,
}

struct Rng(u64);

fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31)) | 1
}

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }
}

fn hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r + m, g + m, b + m]
}

pub fn generate(seed: u64, w: u32, h: u32) -> Art {
    let mut rng = Rng(mix(seed));
    for _ in 0..4 {
        rng.next();
    }
    let hue = rng.next() * 360.0;
    let hue2 = hue + 40.0 + rng.next() * 90.0;
    let top = hsl(hue, 0.55, 0.16);
    let bottom = hsl(hue2, 0.65, 0.34);
    let glow = hsl(hue + 15.0, 0.9, 0.62);
    let blobs: Vec<(f32, f32, f32, [f32; 3], f32)> = (0..5)
        .map(|i| {
            let c = if i % 2 == 0 {
                hsl(hue2 + 20.0 * i as f32, 0.8, 0.55)
            } else {
                hsl(hue - 25.0 * i as f32, 0.7, 0.45)
            };
            (
                rng.next(),
                rng.next() * 0.8,
                0.15 + rng.next() * 0.35,
                c,
                0.25 + rng.next() * 0.35,
            )
        })
        .collect();
    let sun = (
        0.2 + rng.next() * 0.6,
        0.25 + rng.next() * 0.25,
        0.12 + rng.next() * 0.1,
    );
    let horizon = 0.62 + rng.next() * 0.12;
    let aspect = w as f32 / h as f32;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let mut acc = [0.0f32; 3];
    let mut acc_w = 0.0f32;
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let mut c = [
                top[0] + (bottom[0] - top[0]) * v,
                top[1] + (bottom[1] - top[1]) * v,
                top[2] + (bottom[2] - top[2]) * v,
            ];
            for (bx, by, br, bc, ba) in &blobs {
                let dx = (u - bx) * aspect;
                let dy = v - by;
                let d = (dx * dx + dy * dy).sqrt() / br;
                let k = (1.0 - d).clamp(0.0, 1.0);
                let k = k * k * (3.0 - 2.0 * k) * ba;
                for i in 0..3 {
                    c[i] = c[i] * (1.0 - k) + bc[i] * k;
                }
            }
            let dx = (u - sun.0) * aspect;
            let dy = v - sun.1;
            let d = (dx * dx + dy * dy).sqrt();
            let k = (1.0 - d / sun.2).clamp(0.0, 1.0);
            let edge = ((sun.2 - d) / (sun.2 * 0.18)).clamp(0.0, 1.0);
            let disc = edge * edge * (3.0 - 2.0 * edge) * 0.9;
            let halo = (1.0 - d / (sun.2 * 3.0)).clamp(0.0, 1.0).powi(2) * 0.45;
            for i in 0..3 {
                c[i] = c[i] * (1.0 - halo) + glow[i] * halo;
                c[i] = c[i] * (1.0 - disc * k.clamp(0.4, 1.0)) + glow[i] * disc * k.clamp(0.4, 1.0);
            }
            if v > horizon {
                let t = (v - horizon) / (1.0 - horizon);
                for ch in &mut c {
                    *ch *= 0.55 - 0.3 * t;
                }
            }
            let grain = (((x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663)) & 255) as f32
                / 255.0
                - 0.5)
                * 0.025;
            let px = [c[0] + grain, c[1] + grain, c[2] + grain];
            let sat =
                px.iter().cloned().fold(0.0, f32::max) - px.iter().cloned().fold(1.0, f32::min);
            let wgt = sat * sat + 0.001;
            for i in 0..3 {
                acc[i] += px[i] * wgt;
            }
            acc_w += wgt;
            for ch in px {
                rgba.push((ch.clamp(0.0, 1.0) * 255.0) as u8);
            }
            rgba.push(255);
        }
    }
    let mut accent = [acc[0] / acc_w, acc[1] / acc_w, acc[2] / acc_w];
    let mx = accent.iter().cloned().fold(0.0, f32::max).max(0.01);
    for a in &mut accent {
        *a = (*a / mx * 0.95).clamp(0.0, 1.0);
    }
    Art {
        w,
        h,
        rgba,
        accent: Color::new(accent[0], accent[1], accent[2], 1.0),
    }
}

pub fn placeholder_colors(seed: u64) -> (Color, Color) {
    let mut rng = Rng(mix(seed));
    for _ in 0..3 {
        rng.next();
    }
    let hue = rng.next() * 360.0;
    let a = hsl(hue, 0.35, 0.22);
    let b = hsl(hue + 35.0, 0.45, 0.30);
    (
        Color::new(a[0], a[1], a[2], 1.0),
        Color::new(b[0], b[1], b[2], 1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_art() {
        let a = generate(42, 32, 48);
        let b = generate(42, 32, 48);
        assert_eq!(a.rgba, b.rgba);
        assert_ne!(a.rgba, generate(43, 32, 48).rgba);
    }

    #[test]
    fn accent_is_bright_enough_to_glow() {
        for seed in 0..20u64 {
            let a = generate(seed.wrapping_mul(7919), 32, 48).accent;
            assert!(a.r.max(a.g).max(a.b) > 0.8);
        }
    }
}
