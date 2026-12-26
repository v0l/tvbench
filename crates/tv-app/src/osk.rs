use std::sync::atomic::{AtomicBool, Ordering};

use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_ui::{KeyTone, key};

static SYSTEM_KEYBOARD: AtomicBool = AtomicBool::new(false);

pub fn provide_system_keyboard() {
    SYSTEM_KEYBOARD.store(true, Ordering::Relaxed);
}

pub fn system_keyboard() -> bool {
    SYSTEM_KEYBOARD.load(Ordering::Relaxed)
}

pub fn show_key(
    p: &mut Painter,
    m: &mut dyn glass_bench_ui::TextMeasure,
    rect: Rect,
    label: &str,
    focus: f32,
    tone: KeyTone,
) {
    key(p, &crate::ui::skin(), m, rect, label, focus, tone);
}

pub struct EntryPaint<'a> {
    pub kb: &'a glass_bench_core::keyboard::Keyboard,
    pub keys: &'a crate::ui::FocusAnim,
    pub time: f32,
    pub reduced: bool,
    pub title: &'a str,
    pub line: &'a str,
    pub line_color: glass_bench_core::geom::Color,
}

pub fn show_entry(
    st: &mut crate::stage::Stage,
    p: &mut Painter,
    hits: &mut glass_bench_core::router::Hits,
    lay: &crate::layout::Layout,
    e: &EntryPaint,
) {
    use crate::ui::{self, glass};
    let dy = lay.vshift();
    let x = lay.col_x();
    ui::text_at(
        p,
        (x, 110.0 + dy),
        e.title,
        (52.0, 700, 1.0),
        Some(lay.col_w().min(1080.0)),
        1,
    );
    glass_bench_ui::colored_text(
        p,
        (x, 178.0 + dy),
        e.line,
        glass_bench_ui::ColoredText {
            width: Some(lay.col_w()),
            lines: 1,
            ..glass_bench_ui::ColoredText::new(26.0, 400, e.line_color)
        },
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
    show_keys(p, &mut st.r, hits, e.kb, e.keys, x, 372.0 + dy);
}

pub fn show_keys(
    p: &mut Painter,
    m: &mut dyn glass_bench_ui::TextMeasure,
    hits: &mut glass_bench_core::router::Hits,
    kb: &glass_bench_core::keyboard::Keyboard,
    keys: &crate::ui::FocusAnim,
    x: f32,
    keys_y: f32,
) {
    const KEY_H: f32 = 80.0;
    let l = kb.layout();
    let unit = 96.0;
    let pitch = KEY_H + l.key_gap * unit;
    let letter_rows = if system_keyboard() { 0 } else { l.row_count() };
    for r in 0..letter_rows {
        for c in 0..l.rows[r].chars().count() {
            let Some(cell) = kb.cell(r, c) else {
                continue;
            };
            let (a, b) = l.key_span(c);
            let rect = Rect::new(
                x + a * unit,
                keys_y + r as f32 * pitch,
                (b - a) * unit,
                KEY_H,
            );
            hits.item(rect, None, r, c);
            show_key(p, m, rect, &kb.label(cell), keys.amt(r, c), KeyTone::Plain);
        }
    }
    let y = keys_y + l.action_row() as f32 * pitch + 8.0;
    for (c, (a, b)) in l.action_spans().into_iter().enumerate() {
        let Some(cell) = kb.cell(l.action_row(), c) else {
            continue;
        };
        let rect = Rect::new(x + a * unit, y, (b - a) * unit, KEY_H);
        hits.item(rect, None, l.action_row(), c);
        let tone = KeyTone::of(cell, kb.shift);
        show_key(
            p,
            m,
            rect,
            &kb.label(cell),
            keys.amt(l.action_row(), c),
            tone,
        );
    }
}
