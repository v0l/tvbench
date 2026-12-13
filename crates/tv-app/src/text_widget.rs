use glass_bench_render::{Painter, TextStyle};
use glass_bench_ui::{TextInputState, text_input_geometry, text_input_layout};
use tv_core::geom::Rect;
use tv_core::text_field::TextField;

use glass_bench_core::router::FieldGeom;
use crate::stage::Stage;
use crate::ui::{paper, txt};

const CARET_W: f32 = 3.0;
const BLINK_RATE: f32 = 1.6;
const BLINK_ON: f32 = 0.6;

fn taller(r: Rect, d: f32) -> Rect {
    Rect::new(r.x, r.y - d, r.w, r.h + d * 2.0)
}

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
    let mut theme = crate::ui::skin().theme;
    theme.text_input.text_size = look.size;
    theme.text_input.pad = look.pad;
    theme.text_input.min_height = 0.0;
    theme.text_input.caret_width = CARET_W;
    let d = field.display();
    let layout = text_input_layout(&theme, rect);
    let mut state = TextInputState::new(&theme);
    state.fit(
        &mut st.r,
        &theme.text_input,
        &layout,
        &d,
        theme.type_scale.medium,
    );
    let g = text_input_geometry(&mut st.r, &theme, &layout, &d, &state);
    let width = |st: &mut Stage, b: usize| {
        glass_bench_ui::TextMeasure::width(
            &mut st.r,
            &d.text[..b],
            look.size,
            theme.type_scale.medium,
        )
    };
    let edges: Vec<(usize, f32)> = d
        .boundaries()
        .into_iter()
        .map(|b| (b, width(st, b) - state.scroll()))
        .filter(|(_, x)| *x >= 0.0)
        .collect();
    let style = TextStyle::new(look.size, theme.type_scale.medium, txt(1.0));
    let inner = Rect::new(layout.text.x - 4.0, rect.y, layout.text.w + 8.0, rect.h);
    p.push_clip(inner);
    if let Some(sel) = g.selection {
        p.fill(taller(sel, 2.0), 6.0, paper(0.3));
    }
    if d.text.is_empty() {
        p.text(
            layout.text.x,
            layout.text.y,
            look.placeholder,
            TextStyle::new(look.size, theme.type_scale.medium, txt(0.45))
                .width(layout.text.w)
                .lines(1),
        );
    } else {
        let start = d
            .boundaries()
            .into_iter()
            .find(|b| width(st, *b) >= state.scroll() - 0.5)
            .unwrap_or(0);
        let x = layout.text.x + width(st, start) - state.scroll();
        let shown = &d.text[start..];
        let full = width(st, d.text.len()) - width(st, start);
        p.text(
            x,
            layout.text.y,
            shown,
            style.width(full + look.size).lines(1),
        );
    }
    if let Some(u) = g.underline {
        p.fill(Rect::new(u.x, u.bottom() - 3.0, u.w, 3.0), 1.5, paper(0.9));
    }
    if look.focused && (look.reduced || (look.time * BLINK_RATE).fract() < BLINK_ON) {
        p.fill(taller(g.caret, 2.0), CARET_W * 0.5, paper(0.95));
    }
    p.pop_clip();
    FieldGeom {
        rect,
        text_x: layout.text.x,
        caret_x: g.caret.x - layout.text.x,
        edges,
    }
}
