use tv_core::geom::Rect;
use tv_render::{Painter, TextAlign, TextStyle};

use crate::ui::{INK, paper};

pub fn paint_key(p: &mut Painter, rect: Rect, label: &str, focus: f32, size: f32, primary: bool) {
    let f = focus.clamp(0.0, 1.0);
    p.push_scale_about(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, 1.0 + 0.1 * f);
    if f > 0.02 {
        p.glow(rect, 24.0, 36.0, paper(0.28 * f));
    }
    let rest = if primary { 0.2 } else { 0.10 };
    p.fill(rect, 24.0, paper(rest + (0.96 - rest) * f));
    let col = paper(0.9).mix(INK, f);
    p.text(
        rect.x,
        rect.y + (rect.h - size * 1.25) * 0.5,
        label,
        TextStyle::new(size, 700, col)
            .width(rect.w)
            .align(TextAlign::Center),
    );
    p.pop_transform();
}
