use tv_core::geom::Rect;
use tv_core::text_field::TextField;
use tv_render::{Painter, TextStyle};

use crate::pointer::FieldGeom;
use crate::stage::Stage;
use crate::ui::{INK, paper, txt};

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
    let caret_x = width(&d.text[..d.caret]);
    let offset = (caret_x - limit + 6.0).max(0.0);
    let text_x = rect.x + look.pad - offset;
    let line = look.size * 1.25;
    let y = rect.y + (rect.h - line) * 0.5;
    let inner = Rect::new(
        rect.x + look.pad - 4.0,
        rect.y,
        limit + 8.0,
        rect.h,
    );
    let mut edges = Vec::new();
    for b in d.boundaries() {
        edges.push((b, width(&d.text[..b])));
    }
    p.push_clip(inner);
    if let Some((a, b)) = d.selection {
        let (xa, xb) = (width(&d.text[..a]), width(&d.text[..b]));
        p.fill(
            Rect::new(text_x + xa, y - 2.0, xb - xa, line + 4.0),
            6.0,
            paper(0.3),
        );
    }
    if d.text.is_empty() {
        p.text(
            rect.x + look.pad,
            y,
            look.placeholder,
            TextStyle::new(look.size, 500, txt(0.45))
                .width(limit)
                .lines(1),
        );
    } else {
        let full = width(&d.text);
        p.text(
            text_x,
            y,
            &d.text,
            style.width(full + look.size).lines(1),
        );
    }
    if let Some((a, b)) = d.preedit {
        let (xa, xb) = (width(&d.text[..a]), width(&d.text[..b]));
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
    let _ = INK;
    FieldGeom {
        rect,
        text_x,
        caret_x,
        edges,
    }
}
