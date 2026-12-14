use tv_core::geom::Rect;
use glass_bench_render::{Painter, TextAlign, TextStyle};

use crate::ui::{ink, paper};

pub fn system_keyboard() -> bool {
    cfg!(feature = "ios")
}

pub fn paint_key(p: &mut Painter, rect: Rect, label: &str, focus: f32, size: f32, primary: bool) {
    let f = focus.clamp(0.0, 1.0);
    if crate::ui::pointer_mode() && f > 0.02 {
        let rest = if primary { 0.2 } else { 0.10 };
        p.fill(rect, 24.0, paper(crate::ui::hover_fill(rest) * f));
        p.ring(rect.inflate(2.0), 26.0, 4.0, paper(0.95 * f));
        p.text(
            rect.x,
            rect.y + (rect.h - size * 1.25) * 0.5,
            label,
            TextStyle::new(size, 700, paper(1.0))
                .width(rect.w)
                .align(TextAlign::Center),
        );
        return;
    }
    p.push_scale_about(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, 1.0 + 0.1 * f);
    if f > 0.02 {
        p.glow(rect, 24.0, 36.0, paper(0.28 * f));
    }
    let rest = if primary { 0.2 } else { 0.10 };
    p.fill(rect, 24.0, paper(rest + (0.96 - rest) * f));
    let col = paper(0.9).mix(ink(), f);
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

pub struct EntryPaint<'a> {
    pub kb: &'a tv_core::setup::Keyboard,
    pub keys: &'a crate::ui::FocusAnim,
    pub time: f32,
    pub reduced: bool,
    pub title: &'a str,
    pub line: &'a str,
    pub line_color: tv_core::geom::Color,
}

pub fn paint_entry(
    st: &mut crate::stage::Stage,
    p: &mut Painter,
    hits: &mut glass_bench_core::router::Hits,
    lay: &crate::layout::Layout,
    e: &EntryPaint,
) {
    use crate::ui::{glass, txt};
    let dy = lay.vshift();
    let x = lay.col_x();
    p.text(
        x,
        110.0 + dy,
        e.title,
        TextStyle::new(52.0, 700, txt(1.0))
            .width(lay.col_w().min(1080.0))
            .lines(1),
    );
    p.text(
        x,
        178.0 + dy,
        e.line,
        TextStyle::new(26.0, 400, e.line_color)
            .width(lay.col_w())
            .lines(1),
    );
    let field = Rect::new(x, 232.0 + dy, 1068.0f32.min(lay.col_w()), 104.0);
    glass(p, field, 52.0, 0.28);
    let geom = crate::text_widget::paint(
        st,
        p,
        field,
        &e.kb.field,
        &crate::text_widget::FieldLook {
            size: 44.0,
            pad: 44.0,
            focused: true,
            time: e.time,
            reduced: e.reduced,
            placeholder: "Start typing",
        },
    );
    hits.set_field(geom);
    paint_keys(p, hits, e.kb, e.keys, x, 372.0 + dy);
}

pub fn paint_keys(
    p: &mut Painter,
    hits: &mut glass_bench_core::router::Hits,
    kb: &tv_core::setup::Keyboard,
    keys: &crate::ui::FocusAnim,
    x: f32,
    keys_y: f32,
) {
    use tv_core::setup::keyboard::{ACTION_ROW, ACTION_W, COLS, KEY_GAP, KEY_W, ROWS};
    const KEY_H: f32 = 80.0;
    let letter_rows = if system_keyboard() { 0 } else { ROWS.len() };
    for r in 0..letter_rows {
        for c in 0..COLS {
            let Some(cell) = kb.cell(r, c) else {
                continue;
            };
            let rect = Rect::new(
                x + c as f32 * (KEY_W + KEY_GAP),
                keys_y + r as f32 * (KEY_H + KEY_GAP),
                KEY_W,
                KEY_H,
            );
            hits.item(rect, None, r, c);
            paint_key(p, rect, &kb.label(cell), keys.amt(r, c), 36.0, false);
        }
    }
    let mut kx = x;
    let y = keys_y + ACTION_ROW as f32 * (KEY_H + KEY_GAP) + 8.0;
    for (c, w) in ACTION_W.iter().enumerate() {
        let Some(cell) = kb.cell(ACTION_ROW, c) else {
            continue;
        };
        let rect = Rect::new(kx, y, *w, KEY_H);
        hits.item(rect, None, ACTION_ROW, c);
        let primary = matches!(cell, tv_core::setup::Cell::Done);
        let lit = matches!(cell, tv_core::setup::Cell::Shift) && kb.shift;
        paint_key(
            p,
            rect,
            &kb.label(cell),
            keys.amt(ACTION_ROW, c).max(if lit { 0.5 } else { 0.0 }),
            30.0,
            primary,
        );
        kx += w + KEY_GAP;
    }
}

