use std::collections::HashMap;

use glass_bench_core::Color;
use glass_bench_core::Rect;
use glass_bench_core::focus::{Focus, FocusGrid};
use glass_bench_core::motion::{Spring, SpringConfig, curve, spring_cfg, time};
use glass_bench_render::{Painter, Renderer, TextAlign, TextStyle};

use crate::theme::{Skin, Theme};

pub fn glass(p: &mut Painter, s: &Skin, rect: Rect, radius: f32, dark: f32) {
    let g = &s.theme.glass;
    if s.theme.high_contrast {
        p.fill(rect, radius, s.ink(g.high_contrast_fill));
        p.ring(
            rect,
            radius,
            g.high_contrast_ring_width,
            s.paper(g.high_contrast_ring_alpha),
        );
        return;
    }
    p.blurred_backdrop(rect, radius, g.blur);
    p.fill(rect, radius, s.ink(dark));
    p.fill(rect, radius, s.paper(g.tint));
    p.ring(rect, radius, g.ring_width, s.paper(g.ring_alpha));
}

pub fn panel_colors(s: &Skin) -> (Color, Color) {
    if s.theme.high_contrast {
        (s.ink(0.96), s.paper(0.95))
    } else {
        (s.ink(0.5), s.paper(0.75))
    }
}

pub fn pill_focus(
    p: &mut Painter,
    s: &Skin,
    rect: Rect,
    radius: f32,
    f: f32,
    rest: f32,
    glow: f32,
) -> f32 {
    let t = &s.theme.focus;
    let f = f.clamp(0.0, 1.0);
    if s.pointer {
        p.fill(
            rect,
            radius,
            s.paper(rest + (t.pointer_rest_cap - rest).max(0.0) * f),
        );
        if f > 0.02 {
            p.ring(
                rect.inflate(1.0),
                radius + 1.0,
                t.pointer_ring_width,
                s.paper(t.pointer_ring_alpha * f),
            );
        }
        return 0.0;
    }
    if f > 0.02 && glow > 0.0 {
        p.glow(rect, radius, glow, s.paper(t.glow_alpha * f));
    }
    p.fill(rect, radius, s.paper(rest + (t.fill - rest) * f));
    f
}

pub fn blur_ramp(p: &mut Painter, rect: Rect, bands: usize) {
    let bh = rect.h / bands as f32;
    for i in 0..bands {
        let t = (i + 1) as f32 / bands as f32;
        let a = t * t * (3.0 - 2.0 * t);
        p.blurred_backdrop(
            Rect::new(rect.x, rect.y + bh * i as f32, rect.w, bh + 0.5),
            0.0,
            a,
        );
    }
}

pub fn contrast_ratio(a: Color, b: Color) -> f32 {
    fn lin(c: f32) -> f32 {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    fn lum(c: Color) -> f32 {
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }
    let (la, lb) = (lum(a), lum(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[allow(clippy::too_many_arguments)]
pub fn tab_bar(
    r: &mut Renderer,
    p: &mut Painter,
    s: &Skin,
    tabs: &[&str],
    anim: &FocusAnim,
    focus_row: Option<usize>,
    x: f32,
    y: f32,
    selected: usize,
) -> Vec<Rect> {
    let th = &s.theme;
    let size = th.type_scale.tab;
    let pill_h = th.spacing.tab_height;
    let pad = th.spacing.tab_pad;
    let mut cx = x;
    let mut rects = Vec::new();
    for (i, name) in tabs.iter().enumerate() {
        let style = TextStyle::new(size, th.type_scale.bold, s.txt(0.86));
        let tw = r.measure_text(name, &style).width;
        let w = tw + pad * 2.0;
        let rect = Rect::new(cx, y, w, pill_h);
        rects.push(rect);
        let f = focus_row
            .map(|row| anim.amt(row, i))
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let ty = rect.y + (pill_h - size * th.type_scale.line_height) * 0.5;
        if f > 0.02 && s.pointer {
            p.fill(
                rect,
                pill_h * 0.5,
                s.paper(th.focus.pointer_rest_cap * f + 0.14 * (i == selected) as u8 as f32),
            );
            p.ring(
                rect,
                pill_h * 0.5,
                th.focus.pointer_ring_width,
                s.paper(th.focus.pointer_ring_alpha * f),
            );
            p.text(
                rect.x + pad,
                ty,
                name,
                TextStyle::new(size, th.type_scale.bold, s.txt(1.0)).width(tw + 4.0),
            );
            cx += w + th.spacing.tab_gap;
            continue;
        }
        if f > 0.02 {
            p.push_scale_about(
                rect.x + w * 0.5,
                rect.y + pill_h * 0.5,
                1.0 + th.focus.tab_scale_gain * f,
            );
            p.glow(
                rect,
                pill_h * 0.5,
                th.focus.tab_glow_blur,
                s.paper(th.focus.glow_alpha * f),
            );
            p.fill(rect, pill_h * 0.5, s.paper(th.focus.fill * f));
            p.text(
                rect.x + pad,
                ty,
                name,
                TextStyle::new(size, th.type_scale.bold, s.ink(f)).width(tw + 4.0),
            );
            p.pop_transform();
        }
        let a = 1.0 - f;
        if a > 0.02 {
            let sel = i == selected;
            if sel {
                p.fill(rect, pill_h * 0.5, s.paper(0.14 * a));
            }
            let c = s.paper((if sel { 0.98_f32 } else { 0.7 }) * a);
            p.text(
                rect.x + pad,
                ty,
                name,
                TextStyle::new(
                    size,
                    if sel {
                        th.type_scale.bold
                    } else {
                        th.type_scale.medium
                    },
                    c,
                )
                .width(tw + 4.0),
            );
        }
        cx += w + th.spacing.tab_gap;
    }
    rects
}

#[allow(clippy::too_many_arguments)]
pub fn button(
    r: &mut Renderer,
    p: &mut Painter,
    s: &Skin,
    label: &str,
    x: f32,
    y: f32,
    focus: f32,
    shine: Option<f32>,
    primary: bool,
    accent: Color,
) -> f32 {
    let th = &s.theme;
    let size = th.type_scale.button;
    let style = TextStyle::new(size, th.type_scale.bold, th.ink);
    let tw = r.measure_text(label, &style).width;
    let w = tw + th.spacing.button_pad * 2.0;
    let hgt = th.spacing.button_height;
    let rect = Rect::new(x, y, w, hgt);
    let f = focus.clamp(0.0, 1.2);
    p.push_scale_about(
        x + w * 0.5,
        y + hgt * 0.5,
        1.0 + th.focus.button_scale_gain * f,
    );
    if f > 0.02 {
        p.glow(
            rect,
            hgt * 0.5,
            th.focus.button_glow_blur,
            accent.alpha(th.focus.button_glow_alpha * f.min(1.0)),
        );
        p.shadow(
            rect,
            hgt * 0.5,
            40.0,
            Color::BLACK.alpha(0.45 * f.min(1.0)),
            0.0,
            10.0,
        );
    }
    let hc = th.high_contrast;
    let hover = s.pointer && f > 0.02;
    let hover_ring = f.min(1.0);
    let f = if hover { 0.0 } else { f };
    if primary || f > 0.02 {
        p.fill(
            rect,
            hgt * 0.5,
            if primary { s.paper(0.16) } else { s.paper(0.0) },
        );
        p.fill(rect, hgt * 0.5, s.paper(th.focus.fill).fade(f.min(1.0)));
    } else if hc {
        p.fill(rect, hgt * 0.5, s.ink(th.glass.high_contrast_fill));
    } else {
        p.fill(rect, hgt * 0.5, s.paper(0.12));
    }
    if !primary {
        let ring_a = if hc { 0.8 } else { 0.2 };
        let ring_w = if hc {
            th.glass.high_contrast_ring_width
        } else {
            th.glass.ring_width
        };
        p.ring(
            rect,
            hgt * 0.5,
            ring_w,
            s.paper(ring_a * (1.0 - f.min(1.0))),
        );
    }
    if hc && f > 0.02 {
        p.ring(
            rect.inflate(th.focus.high_contrast_ring_grow),
            hgt * 0.5 + th.focus.high_contrast_ring_grow,
            th.focus.high_contrast_ring_width,
            Color::WHITE.alpha(f.min(1.0)),
        );
    }
    if hover {
        p.ring(
            rect.inflate(3.0),
            hgt * 0.5 + 3.0,
            4.0,
            s.paper(0.95 * hover_ring),
        );
    }
    let c = s.paper(0.95).mix(th.ink, f.min(1.0));
    p.text(
        x + th.spacing.button_pad,
        y + (hgt - size * th.type_scale.line_height) * 0.5,
        label,
        TextStyle::new(size, th.type_scale.bold, c).width(tw + 4.0),
    );
    if let Some(sh) = shine {
        p.shine(rect, hgt * 0.5, sh, s.paper(0.35));
    }
    p.pop_transform();
    w
}

pub fn pill_width(r: &mut Renderer, s: &Skin, text: &str, size: f32) -> f32 {
    let style = TextStyle::new(size, s.theme.type_scale.bold, s.theme.paper)
        .width(2000.0)
        .lines(1);
    r.measure_text(text, &style).width.ceil() + size * 1.1
}

pub fn pill_colors(s: &Skin, solid: bool) -> (Color, Color, Color) {
    if s.theme.high_contrast {
        if solid {
            (s.paper(1.0), s.paper(1.0), s.theme.ink)
        } else {
            (s.ink(0.96), s.paper(0.9), Color::WHITE)
        }
    } else if solid {
        (s.paper(0.92), s.paper(0.0), s.theme.ink)
    } else {
        (s.ink(0.8), s.paper(0.42), s.paper(0.96))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn pill(
    r: &mut Renderer,
    p: &mut Painter,
    s: &Skin,
    x: f32,
    y: f32,
    h: f32,
    text: &str,
    solid: bool,
) -> f32 {
    let size = (h * 0.55).round();
    let w = pill_width(r, s, text, size);
    let rect = Rect::new(x, y, w, h);
    let (fill, ring, ink) = pill_colors(s, solid);
    p.fill(rect, h * 0.5, fill);
    if ring.a > 0.0 {
        let rw = if s.theme.high_contrast {
            s.theme.glass.high_contrast_ring_width
        } else {
            s.theme.glass.ring_width
        };
        p.ring(rect, h * 0.5, rw, ring);
    }
    let style = TextStyle::new(size, s.theme.type_scale.bold, ink).width(w);
    p.text(
        x + size * 0.55,
        y + (h - size * s.theme.type_scale.line_height) * 0.5,
        text,
        style.width(w - size * 0.55),
    );
    w
}

#[allow(clippy::too_many_arguments)]
pub fn message_fit(
    r: &mut Renderer,
    p: &mut Painter,
    s: &Skin,
    x: f32,
    y: f32,
    max_w: f32,
    title: &str,
    hint: &str,
) {
    let t = &s.theme.type_scale;
    let w = max_w.clamp(240.0, 1400.0);
    let title_style = TextStyle::new(t.title, t.bold, s.txt(0.9))
        .width(w)
        .lines(2);
    let h = r.measure_text(title, &title_style).height;
    p.text(x, y, title, title_style);
    p.text(
        x,
        y + h + s.theme.spacing.message_gap,
        hint,
        TextStyle::new(t.hint, t.regular, s.txt(0.62))
            .width(w)
            .lines(2),
    );
}

pub fn message(p: &mut Painter, s: &Skin, x: f32, y: f32, title: &str, hint: &str) {
    let t = &s.theme.type_scale;
    p.text(
        x,
        y,
        title,
        TextStyle::new(t.title, t.bold, s.txt(0.9))
            .width(1400.0)
            .lines(2),
    );
    p.text(
        x,
        y + 56.0,
        hint,
        TextStyle::new(t.hint, t.regular, s.txt(0.62))
            .width(1400.0)
            .lines(2),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn skeleton_row(
    p: &mut Painter,
    s: &Skin,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    pitch: f32,
    n: usize,
    t: f32,
) {
    let radius = s.theme.radii.skeleton;
    for i in 0..n {
        let rect = Rect::new(x + i as f32 * pitch, y, w, h);
        p.fill(rect, radius, s.paper(0.07));
        let sweep = ((t * 0.8 - i as f32 * 0.12).rem_euclid(2.0)) / 2.0;
        p.push_clip(rect);
        p.shine(rect, radius, sweep, s.paper(0.10));
        p.pop_clip();
    }
}

pub fn toast(
    r: &mut Renderer,
    p: &mut Painter,
    s: &Skin,
    bounds: Rect,
    text: &str,
    alpha: f32,
) -> Rect {
    let t = &s.theme.type_scale;
    let style = TextStyle::new(t.hint, t.medium, s.txt(0.95)).lines(1);
    let tw = r.measure_text(text, &style.width(bounds.w * 0.8)).width;
    let pad = s.theme.spacing.tab_pad;
    let h = t.hint * t.line_height + pad;
    let w = (tw + pad * 2.0).min(bounds.w);
    let rect = Rect::new(
        bounds.x + (bounds.w - w) * 0.5,
        bounds.bottom() - h - pad * 2.0,
        w,
        h,
    );
    p.push_alpha(alpha);
    glass(p, s, rect, h * 0.5, 0.35);
    p.text(
        rect.x + pad,
        rect.y + (h - t.hint * t.line_height) * 0.5,
        text,
        style.width(tw + 4.0).align(TextAlign::Left),
    );
    p.pop_alpha();
    rect
}

pub fn rail_rects(
    area: Rect,
    count: usize,
    card_w: f32,
    card_h: f32,
    gap: f32,
    scroll: f32,
) -> Vec<Rect> {
    (0..count)
        .map(|i| {
            Rect::new(
                area.x + i as f32 * (card_w + gap) - scroll,
                area.y,
                card_w,
                card_h,
            )
        })
        .collect()
}

pub fn list_rects(area: Rect, count: usize, row_h: f32, gap: f32, scroll: f32) -> Vec<Rect> {
    (0..count)
        .map(|i| {
            Rect::new(
                area.x,
                area.y + i as f32 * (row_h + gap) - scroll,
                area.w,
                row_h,
            )
        })
        .collect()
}

#[derive(Default)]
pub struct FocusAnim {
    springs: HashMap<(usize, usize), Spring>,
    shine: HashMap<(usize, usize), f32>,
    cfg: Option<SpringConfig>,
    shine_seconds: Option<f32>,
    reduced: bool,
}

impl FocusAnim {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn themed(theme: &Theme) -> Self {
        Self {
            cfg: Some(SpringConfig {
                stiffness: theme.motion.focus_stiffness,
                damping: theme.motion.focus_damping,
            }),
            shine_seconds: Some(theme.motion.shine_seconds),
            reduced: theme.reduced_motion,
            ..Self::default()
        }
    }

    fn spring_cfg(&self) -> SpringConfig {
        self.cfg.unwrap_or(spring_cfg::FOCUS_SCALE)
    }

    fn shine_len(&self) -> f32 {
        self.shine_seconds.unwrap_or(time::SHINE)
    }

    pub fn sync(&mut self, grid: &FocusGrid, snap: bool) {
        let f = grid.focus();
        let cfg = self.spring_cfg();
        let snap = snap || self.reduced;
        for r in 0..grid.row_count() {
            for c in 0..grid.rows()[r].len {
                let on = r == f.row && c == f.col;
                let sp = self
                    .springs
                    .entry((r, c))
                    .or_insert_with(|| Spring::new(0.0, cfg));
                sp.set_target(if on { 1.0 } else { 0.0 });
                if snap {
                    sp.snap(if on { 1.0 } else { 0.0 });
                }
            }
        }
    }

    pub fn moved_to(&mut self, f: Focus) {
        self.shine.insert((f.row, f.col), 0.0);
    }

    pub fn blur(&mut self) {
        for sp in self.springs.values_mut() {
            sp.set_target(0.0);
        }
    }

    pub fn step(&mut self, dt: f32, reduced: bool) {
        let reduced = reduced || self.reduced;
        for sp in self.springs.values_mut() {
            if reduced {
                let tgt = sp.target;
                sp.snap(tgt);
            } else {
                sp.step(dt);
            }
        }
        for v in self.shine.values_mut() {
            *v += dt;
        }
        let keep = self.shine_len() + 0.5;
        self.shine.retain(|_, v| *v < keep);
    }

    pub fn amt(&self, r: usize, c: usize) -> f32 {
        self.springs.get(&(r, c)).map(|s| s.value).unwrap_or(0.0)
    }

    pub fn shine_at(&self, r: usize, c: usize, reduced: bool) -> Option<f32> {
        if reduced || self.reduced {
            return None;
        }
        let e = *self.shine.get(&(r, c))?;
        let d = self.shine_len();
        if e < 0.12 || e > d + 0.12 {
            return None;
        }
        Some(curve::SCREEN.at(((e - 0.12) / d).clamp(0.0, 1.0)))
    }
}
