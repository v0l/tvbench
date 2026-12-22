use glass_bench_core::geom::Color;
use tv_core::media::MediaKind;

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
    fn new(seed: u64) -> Rng {
        let mut r = Rng(mix(seed));
        for _ in 0..4 {
            r.next();
        }
        r
    }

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

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn over(dst: &mut [f32; 3], src: [f32; 3], a: f32) {
    for i in 0..3 {
        dst[i] = dst[i] * (1.0 - a) + src[i] * a;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Film,
    Series,
    Anime,
    Album,
    Still,
}

pub fn style_for(kind: &MediaKind) -> Style {
    match kind {
        MediaKind::Movie => Style::Film,
        MediaKind::Show | MediaKind::Season => Style::Series,
        MediaKind::Anime => Style::Anime,
        MediaKind::Album | MediaKind::Music | MediaKind::Track => Style::Album,
        _ => Style::Still,
    }
}

pub fn generate(seed: u64, w: u32, h: u32, style: Style) -> Art {
    let mut rng = Rng::new(seed);
    let hue = rng.next() * 360.0;
    let hue2 = hue + 30.0 + rng.next() * 70.0;
    let top = hsl(hue, 0.6, 0.12);
    let mid = hsl(hue2, 0.7, 0.30);
    let low = hsl(hue2 + 20.0, 0.75, 0.46);
    let glow = hsl(hue + 12.0, 0.9, 0.64);
    let light = hsl(hue2 + 40.0, 0.5, 0.88);
    let sun = (
        0.25 + rng.next() * 0.5,
        0.28 + rng.next() * 0.18,
        0.1 + rng.next() * 0.08,
    );
    let ridge_phase = rng.next() * std::f32::consts::TAU;
    let ridge_freq = 2.0 + rng.next() * 3.0;
    let stripe_angle = rng.next() * std::f32::consts::PI;
    let aspect = w as f32 / h as f32;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let mut acc = [0.0f32; 3];
    let mut acc_w = 0.0f32;
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let mut c = [0.0f32; 3];
            let grad = match style {
                Style::Album => smooth(0.0, 1.0, (u + v) * 0.5),
                _ => v,
            };
            for i in 0..3 {
                c[i] = if grad < 0.5 {
                    top[i] + (mid[i] - top[i]) * (grad * 2.0)
                } else {
                    mid[i] + (low[i] - mid[i]) * ((grad - 0.5) * 2.0)
                };
            }
            match style {
                Style::Film => {
                    let dx = (u - sun.0) * aspect;
                    let dy = v - sun.1;
                    let d = (dx * dx + dy * dy).sqrt();
                    over(&mut c, glow, smooth(sun.2 * 3.0, 0.0, d) * 0.5);
                    over(&mut c, light, smooth(sun.2, sun.2 * 0.82, d) * 0.9);
                    for layer in 0..3 {
                        let base = 0.58 + layer as f32 * 0.12;
                        let ridge = base
                            + 0.045
                                * (u * ridge_freq
                                    * (1.0 + layer as f32 * 0.7)
                                    * std::f32::consts::TAU
                                    + ridge_phase
                                    + layer as f32)
                                    .sin()
                            + 0.02 * (u * 17.0 + layer as f32 * 2.0).sin();
                        if v > ridge {
                            let shade = 0.55 - layer as f32 * 0.15;
                            let tone = [top[0] * shade, top[1] * shade, top[2] * shade];
                            over(&mut c, tone, 0.92);
                        }
                    }
                    let band = smooth(0.62, 0.88, v);
                    over(&mut c, [0.0, 0.0, 0.0], band * 0.55);
                }
                Style::Series => {
                    let s = stripe_angle;
                    let t = (u * s.cos() + v * s.sin()) * 9.0;
                    let stripe = (t.fract() - 0.5).abs() * 2.0;
                    over(&mut c, glow, smooth(0.9, 1.0, stripe) * 0.22);
                    let ring = ((u - 0.5) * aspect).hypot(v - 0.42);
                    over(
                        &mut c,
                        light,
                        smooth(0.30, 0.285, ring) * smooth(0.25, 0.265, ring) * 0.85,
                    );
                    over(&mut c, [0.0, 0.0, 0.0], smooth(0.7, 1.0, v) * 0.55);
                }
                Style::Anime => {
                    let cx = u - 0.5;
                    let cy = v - 0.38;
                    let ang = cy.atan2(cx);
                    let rays = ((ang * 11.0 + ridge_phase).sin() * 0.5 + 0.5).powi(3);
                    over(
                        &mut c,
                        glow,
                        rays * smooth(0.9, 0.1, (cx * cx + cy * cy).sqrt()) * 0.55,
                    );
                    let d = (cx * aspect).hypot(cy);
                    over(&mut c, light, smooth(0.17, 0.15, d) * 0.95);
                    for k in 0..3 {
                        let by = 0.62 + k as f32 * 0.1;
                        let bump = 0.025 * ((u * (5.0 + k as f32 * 3.0) + ridge_phase).sin());
                        if v > by + bump {
                            over(
                                &mut c,
                                [light[0] * 0.5, light[1] * 0.5, light[2] * 0.6],
                                0.2 + 0.18 * k as f32,
                            );
                        }
                    }
                    over(&mut c, [0.0, 0.0, 0.0], smooth(0.8, 1.0, v) * 0.5);
                }
                Style::Album => {
                    let d = ((u - 0.5) * aspect).hypot(v - 0.5);
                    for k in 0..6 {
                        let r = 0.1 + k as f32 * 0.075;
                        over(&mut c, light, smooth(0.006, 0.0, (d - r).abs()) * 0.28);
                    }
                    over(&mut c, glow, smooth(0.12, 0.1, d) * 0.9);
                }
                Style::Still => {
                    let d = ((u - sun.0) * aspect).hypot(v - sun.1);
                    over(&mut c, glow, smooth(0.5, 0.0, d) * 0.35);
                    let ridge = 0.7 + 0.07 * (u * 5.0 + ridge_phase).sin();
                    if v > ridge {
                        over(&mut c, top, 0.8);
                    }
                }
            }
            let vignette = smooth(
                1.15,
                0.45,
                ((u - 0.5) * (u - 0.5) + (v - 0.5) * (v - 0.5)).sqrt() * 1.6,
            );
            for ch in &mut c {
                *ch *= 0.78 + 0.22 * vignette;
            }
            let grain = (((x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663)) & 255) as f32
                / 255.0
                - 0.5)
                * 0.02;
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
    let mut rng = Rng::new(seed);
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
        let a = generate(42, 32, 48, Style::Film);
        let b = generate(42, 32, 48, Style::Film);
        assert_eq!(a.rgba, b.rgba);
        assert_ne!(a.rgba, generate(43, 32, 48, Style::Film).rgba);
    }

    #[test]
    fn kinds_look_different() {
        let base = generate(7, 48, 72, Style::Film).rgba;
        for s in [Style::Series, Style::Anime, Style::Album, Style::Still] {
            assert_ne!(base, generate(7, 48, 72, s).rgba, "{s:?}");
        }
    }

    #[test]
    fn accent_is_bright_enough_to_glow() {
        for seed in 0..20u64 {
            let a = generate(seed.wrapping_mul(7919), 32, 48, Style::Film).accent;
            assert!(a.r.max(a.g).max(a.b) > 0.8);
        }
    }
}
