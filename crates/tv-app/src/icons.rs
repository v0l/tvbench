use tv_core::geom::{Color, Rect};
use glass_bench_render::{Painter, TextAlign, TextStyle};

use crate::overlay::Chip;

#[derive(Clone, Copy)]
enum Dir {
    Left,
    Right,
}

fn wedge(p: &mut Painter, x: f32, cy: f32, w: f32, h: f32, dir: Dir, color: Color) {
    let slices = 14usize;
    let sw = w / slices as f32;
    for i in 0..slices {
        let t = (i as f32 + 0.5) / slices as f32;
        let frac = match dir {
            Dir::Right => 1.0 - t,
            Dir::Left => t,
        };
        let sh = h * frac;
        p.fill(
            Rect::new(x + i as f32 * sw, cy - sh * 0.5, sw + 0.6, sh),
            0.0,
            color,
        );
    }
}

fn bar(p: &mut Painter, x: f32, cy: f32, w: f32, h: f32, color: Color) {
    p.fill(Rect::new(x, cy - h * 0.5, w, h), w * 0.4, color);
}

fn label(p: &mut Painter, rect: Rect, text: &str, size: f32, color: Color) {
    p.text(
        rect.x,
        rect.y + (rect.h - size * 1.25) * 0.5,
        text,
        TextStyle::new(size, 700, color)
            .width(rect.w)
            .align(TextAlign::Center)
            .lines(1),
    );
}

pub struct IconState<'a> {
    pub paused: bool,
    pub muted: bool,
    pub speed: &'a str,
    pub aspect: &'a str,
}

pub fn paint_icon(p: &mut Painter, chip: Chip, rect: Rect, state: &IconState, color: Color) {
    let IconState {
        paused,
        muted,
        speed,
        aspect,
    } = *state;
    let (cx, cy) = rect.center();
    match chip {
        Chip::PlayPause => {
            if paused {
                wedge(p, cx - 8.0, cy, 22.0, 26.0, Dir::Right, color);
            } else {
                bar(p, cx - 9.0, cy, 6.0, 24.0, color);
                bar(p, cx + 3.0, cy, 6.0, 24.0, color);
            }
        }
        Chip::Previous => {
            bar(p, cx - 14.0, cy, 4.0, 22.0, color);
            wedge(p, cx - 8.0, cy, 22.0, 22.0, Dir::Left, color);
        }
        Chip::Next => {
            wedge(p, cx - 14.0, cy, 22.0, 22.0, Dir::Right, color);
            bar(p, cx + 10.0, cy, 4.0, 22.0, color);
        }
        Chip::Back10 => {
            wedge(p, cx - 26.0, cy, 14.0, 18.0, Dir::Left, color);
            label(
                p,
                Rect::new(cx - 10.0, rect.y, 36.0, rect.h),
                "10",
                22.0,
                color,
            );
        }
        Chip::Forward30 => {
            label(
                p,
                Rect::new(cx - 26.0, rect.y, 36.0, rect.h),
                "30",
                22.0,
                color,
            );
            wedge(p, cx + 12.0, cy, 14.0, 18.0, Dir::Right, color);
        }
        Chip::Volume => {
            p.fill(Rect::new(cx - 16.0, cy - 6.0, 8.0, 12.0), 1.5, color);
            wedge(p, cx - 9.0, cy, 14.0, 26.0, Dir::Left, color);
            if muted {
                p.fill(Rect::new(cx + 10.0, cy - 1.5, 14.0, 3.0), 1.5, color);
            } else {
                p.ring(Rect::new(cx + 4.0, cy - 8.0, 16.0, 16.0), 8.0, 2.5, color);
                p.ring(Rect::new(cx + 0.0, cy - 13.0, 26.0, 26.0), 13.0, 2.5, color);
            }
        }
        Chip::Audio => {
            for (i, h) in [10.0, 22.0, 30.0, 18.0, 26.0, 12.0].iter().enumerate() {
                bar(p, cx - 21.0 + i as f32 * 8.0, cy, 4.0, *h, color);
            }
        }
        Chip::Subtitles => {
            let r = Rect::new(cx - 20.0, cy - 14.0, 40.0, 28.0);
            p.ring(r, 6.0, 2.5, color);
            bar(p, cx - 13.0, cy - 2.0, 12.0, 4.0, color);
            bar(p, cx + 3.0, cy - 2.0, 10.0, 4.0, color);
            bar(p, cx - 13.0, cy + 6.0, 8.0, 4.0, color);
            bar(p, cx - 1.0, cy + 6.0, 14.0, 4.0, color);
        }
        Chip::Quality => label(p, rect, "HD", 26.0, color),
        Chip::Speed => label(p, rect, speed, 24.0, color),
        Chip::Aspect => {
            let outer = Rect::new(cx - 20.0, cy - 13.0, 40.0, 26.0);
            p.ring(outer, 4.0, 2.5, color);
            let inner = if aspect == "Fit" {
                Rect::new(cx - 11.0, cy - 7.0, 22.0, 14.0)
            } else {
                Rect::new(cx - 16.0, cy - 9.0, 32.0, 18.0)
            };
            p.fill(inner, 2.0, color);
        }
        Chip::Info => {
            p.ring(
                Rect::new(cx - 15.0, cy - 15.0, 30.0, 30.0),
                15.0,
                2.5,
                color,
            );
            label(
                p,
                Rect::new(cx - 15.0, cy - 15.0, 30.0, 30.0),
                "i",
                22.0,
                color,
            );
        }
        Chip::Stats => {
            for (i, h) in [12.0, 20.0, 30.0].iter().enumerate() {
                bar(
                    p,
                    cx - 14.0 + i as f32 * 14.0,
                    cy + 15.0 - h * 0.5,
                    8.0,
                    *h,
                    color,
                );
            }
        }
    }
}
