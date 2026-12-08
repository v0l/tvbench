use tv_core::geom::Rect;
use tv_core::text_field::TextField;
use glass_bench_render::{Painter, TextStyle};

use crate::pointer::FieldGeom;
use crate::stage::Stage;
use crate::ui::{paper, txt};

pub struct FieldLook<'a> {
    pub size: f32,
    pub pad: f32,
    pub focused: bool,
    pub time: f32,
    pub reduced: bool,
    pub placeholder: &'a str,
}

pub fn paint(
    st: &mut Stage,
    p: &mut Painter,
    rect: Rect,
    field: &TextField,
    look: &FieldLook,
) -> FieldGeom {
    let d = field.display();
    let style = TextStyle::new(look.size, 500, txt(1.0));
    let mut width = |s: &str| {
        if s.is_empty() {
            0.0
        } else {
            st.r.measure_text(s, &style).width
        }
    };
    let limit = rect.w - look.pad * 2.0;
    let bounds = d.boundaries();
    let start = bounds
        .iter()
        .copied()
        .find(|b| *b <= d.caret && width(&d.text[*b..d.caret]) <= limit - 8.0)
        .unwrap_or(d.caret);
    let text_x = rect.x + look.pad;
    let line = look.size * 1.25;
    let y = rect.y + (rect.h - line) * 0.5;
    let rel = |s: &mut dyn FnMut(&str) -> f32, b: usize| s(&d.text[start..b.max(start)]);
    let caret_x = rel(&mut width, d.caret);
    let edges: Vec<(usize, f32)> = bounds
        .iter()
        .copied()
        .filter(|b| *b >= start)
        .map(|b| (b, rel(&mut width, b)))
        .collect();
    let inner = Rect::new(rect.x + look.pad - 4.0, rect.y, limit + 8.0, rect.h);
    p.push_clip(inner);
    if let Some((a, b)) = d.selection {
        let (xa, xb) = (rel(&mut width, a), rel(&mut width, b));
        p.fill(
            Rect::new(text_x + xa, y - 2.0, xb - xa, line + 4.0),
            6.0,
            paper(0.3),
        );
    }
    if d.text.is_empty() {
        p.text(
            text_x,
            y,
            look.placeholder,
            TextStyle::new(look.size, 500, txt(0.45))
                .width(limit)
                .lines(1),
        );
    } else {
        let shown = &d.text[start..];
        let full = width(shown);
        p.text(text_x, y, shown, style.width(full + look.size).lines(1));
    }
    if let Some((a, b)) = d.preedit {
        let (xa, xb) = (rel(&mut width, a), rel(&mut width, b));
        p.fill(
            Rect::new(text_x + xa, y + line - 2.0, xb - xa, 3.0),
            1.5,
            paper(0.9),
        );
    }
    if look.focused && (look.reduced || (look.time * 1.6).fract() < 0.6) {
        p.fill(
            Rect::new(text_x + caret_x, y - 2.0, 3.0, line + 4.0),
            1.5,
            paper(0.95),
        );
    }
    p.pop_clip();
    FieldGeom {
        rect,
        text_x,
        caret_x,
        edges,
    }
}
