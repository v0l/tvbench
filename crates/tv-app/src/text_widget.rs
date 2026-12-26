use glass_bench_core::geom::Rect;
use glass_bench_core::text_field::TextField;
use glass_bench_render::Painter;
use glass_bench_ui::{
    TextInputOptions, TextInputState, text_input_geometry, text_input_layout, text_input_with,
};

use crate::stage::Stage;
use glass_bench_core::router::FieldGeom;

const CARET_W: f32 = 3.0;
pub const BLINK_RATE: f32 = 1.6;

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
    let mut skin = crate::ui::skin();
    let mut theme = skin.theme;
    theme.text_input.text_size = look.size;
    theme.text_input.pad = look.pad;
    theme.text_input.min_height = 0.0;
    theme.text_input.caret_width = CARET_W;
    theme.text_input.radius = rect.h * 0.5;
    theme.text_input.blink_period = 1.0 / BLINK_RATE;
    theme.reduced_motion = look.reduced;
    theme.ink = theme.paper;
    skin.theme = theme;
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
    state.step(look.time);
    let focus = if look.focused { 1.0 } else { 0.0 };
    text_input_with(
        p,
        &skin,
        &mut st.r,
        &layout,
        field,
        &state,
        focus,
        look.placeholder,
        TextInputOptions { fill: false },
    );
    let g = text_input_geometry(&mut st.r, &theme, &layout, &d, &state);
    let edges: Vec<(usize, f32)> = d
        .boundaries()
        .into_iter()
        .map(|b| {
            let w = glass_bench_ui::TextMeasure::width(
                &mut st.r,
                &d.text[..b],
                look.size,
                theme.type_scale.medium,
            );
            (b, w - state.scroll())
        })
        .filter(|(_, x)| *x >= 0.0)
        .collect();
    FieldGeom {
        rect,
        text_x: layout.text.x,
        caret_x: g.caret.x - layout.text.x,
        edges,
    }
}

pub fn scaled(g: FieldGeom, k: f32) -> FieldGeom {
    FieldGeom {
        rect: Rect::new(g.rect.x * k, g.rect.y * k, g.rect.w * k, g.rect.h * k),
        text_x: g.text_x * k,
        caret_x: g.caret_x * k,
        edges: g.edges.into_iter().map(|(b, x)| (b, x * k)).collect(),
    }
}
