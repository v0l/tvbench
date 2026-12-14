use glass_bench_render::{Painter, TextAlign, TextStyle};
use tv_core::geom::Rect;

use crate::glyphs::icon_badge;
use glass_bench_core::router::Hits;
use crate::ui::{self, ink, paper, txt};

pub const ROW_PITCH: f32 = 104.0;
pub const ROW_H: f32 = 92.0;
use crate::theme::Hue;

pub struct FlowRow<'a> {
    pub title: &'a str,
    pub detail: &'a str,
    pub value: &'a str,
    pub error: bool,
    pub icon: Option<&'static str>,
    pub signal: Option<u8>,
    pub selectable: bool,
}

pub fn paint_flow_rows(
    p: &mut Painter,
    hits: &mut Hits,
    panel: Rect,
    rows: &[FlowRow],
    scroll: f32,
    sel: f32,
    reduced: bool,
) {
    let shown = ((panel.h - 12.0) / ROW_PITCH).round() as usize;
    ui::glass(p, panel, 40.0, 0.25);
    p.push_clip(panel);
    let row_y = |i: f32| panel.y + 12.0 + (i - scroll) * ROW_PITCH;
    let pill = Rect::new(panel.x + 12.0, row_y(sel), panel.w - 24.0, ROW_H);
    let sel_row = sel.round().max(0.0) as usize;
    let pill_on = rows.get(sel_row).is_none_or(|r| r.selectable);
    if pill_on && !reduced {
        p.glow(pill, 36.0, 40.0, paper(0.22));
    }
    if pill_on {
        p.fill(pill, 36.0, paper(0.96));
    }
    if pill_on && ui::high_contrast() {
        p.ring(pill.inflate(5.0), 40.0, 5.0, Hue::FocusRing.color());
    }
    for (i, row) in rows.iter().enumerate() {
        let y = row_y(i as f32);
        if y < panel.y - ROW_PITCH || y > panel.bottom() {
            continue;
        }
        if row.selectable {
            hits.item(
                Rect::new(panel.x + 12.0, y, panel.w - 24.0, ROW_H),
                Some(panel),
                i,
                0,
            );
        }
        let f = if row.selectable {
            (1.0 - (i as f32 - sel).abs()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let color = txt(0.92).mix(ink(), f);
        let sub = if row.error {
            Hue::Error.color().mix(Hue::ErrorOnFocus.color(), f)
        } else {
            txt(0.6).mix(ink().alpha(0.7), f)
        };
        let mut tx = panel.x + 48.0;
        if let Some(icon) = row.icon {
            icon_badge(p, Rect::new(tx - 12.0, y + 14.0, 64.0, 64.0), icon);
            tx += 80.0;
        }
        let value_w = if row.value.is_empty() { 0.0 } else { 320.0 };
        let signal_w = if row.signal.is_some() { 160.0 } else { 0.0 };
        let text_w = (panel.right() - tx - 48.0 - value_w - signal_w - 24.0).max(160.0);
        let two = !row.detail.is_empty();
        let ty = if two {
            y + 10.0
        } else {
            y + (ROW_H - 34.0 * 1.25) * 0.5
        };
        p.text(
            tx,
            ty,
            row.title,
            TextStyle::new(34.0, 700, color).width(text_w).lines(1),
        );
        if two {
            p.text(
                tx,
                y + 54.0,
                row.detail,
                TextStyle::new(24.0, 400, sub).width(text_w).lines(1),
            );
        }
        if !row.value.is_empty() {
            let value_color = if row.error && !row.selectable {
                Hue::Error.color()
            } else {
                color
            };
            p.text(
                panel.right() - 48.0 - value_w,
                y + (ROW_H - 30.0 * 1.25) * 0.5,
                row.value,
                TextStyle::new(30.0, 700, value_color)
                    .width(value_w)
                    .align(TextAlign::Right)
                    .lines(1),
            );
        }
        if let Some(sig) = row.signal {
            let lit = (sig as usize).div_ceil(25).clamp(1, 4);
            for b in 0..4 {
                let h = 12.0 + b as f32 * 8.0;
                let bar = Rect::new(
                    panel.right() - 48.0 - 4.0 * 12.0 + b as f32 * 12.0,
                    y + ROW_H * 0.5 + 18.0 - h,
                    7.0,
                    h,
                );
                let c = if b < lit { color } else { color.alpha(0.25) };
                p.fill(bar, 3.0, c);
            }
        }
    }
    p.pop_clip();
    glass_bench_ui::paint_list_scroll_bar(
        p,
        &ui::skin(),
        Rect::new(panel.x, panel.y + 12.0, panel.w, shown as f32 * ROW_PITCH),
        &glass_bench_ui::ListMetrics::new(rows.len(), ROW_PITCH, 0.0, 0),
        scroll * ROW_PITCH,
        1.0,
    );
}
