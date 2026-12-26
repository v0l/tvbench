use glass_bench_core::focus::{Align, FocusGrid, RowSpec};
use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;

use crate::ui::FocusAnim;

pub const KEYS: [&str; 4] = ["abcdefg", "hijklmn", "opqrstu", "vwxyz  "];
pub const KEY_ROWS: usize = 4;
pub const KEY_COLS: usize = 7;

pub fn key_span(r: usize, c: usize) -> (f32, f32) {
    let w = if r == 3 && c >= 5 { 118.0 } else { 78.0 };
    let x = c as f32 * 90.0 + if r == 3 && c == 6 { 40.0 } else { 0.0 };
    (x, x + w)
}

pub fn key_row(r: usize) -> RowSpec {
    RowSpec::strip(KEY_COLS).with_spans((0..KEY_COLS).map(|c| key_span(r, c)).collect())
}

pub fn key_grid(specs: Vec<RowSpec>) -> FocusGrid {
    FocusGrid::new(specs).aligned(Align::Column)
}

pub fn key_char(row: usize, col: usize) -> Option<char> {
    KEYS.get(row)?.chars().nth(col)
}

pub fn key_label(r: usize, c: usize) -> String {
    match (r, c) {
        (3, 5) => "Del".to_string(),
        (3, 6) => "Clear".to_string(),
        _ => key_char(r, c)
            .map(|c| c.to_string())
            .unwrap_or_default(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_keys(
    p: &mut Painter,
    m: &mut dyn glass_bench_ui::TextMeasure,
    hits: &mut glass_bench_core::router::Hits,
    anim: &FocusAnim,
    clip: Rect,
    dx: f32,
    dy: f32,
) {
    let letter_rows = if crate::osk::system_keyboard() {
        0
    } else {
        KEY_ROWS
    };
    for r in 0..letter_rows {
        for c in 0..KEY_COLS {
            let label = key_label(r, c);
            let (x0, x1) = key_span(r, c);
            let rect = Rect::new(96.0 + dx + x0, 300.0 + dy + r as f32 * 90.0, x1 - x0, 76.0);
            let f = anim.amt(r, c).clamp(0.0, 1.0);
            crate::osk::show_key(p, m, rect, &label, f, glass_bench_ui::KeyTone::Plain);
            hits.item(rect, Some(clip), r, c);
        }
    }
}
