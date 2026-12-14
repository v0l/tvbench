use tv_core::geom::{Color, Rect};
use glass_bench_render::{Painter, TextAlign, TextStyle};

use crate::layout::Layout;
use crate::list_scroll::ListScroll;
use crate::overlay_view::Placed;
use crate::playback_info::{PlaybackInfo, Row, Section};
use crate::theme::Hue;
use crate::ui::{ink, glass, paper, txt};

pub const ROW_H: f32 = 44.0;
pub const TITLE_ROW_H: f32 = 56.0;
const HEAD_H: f32 = 96.0;
const FOOT_H: f32 = 84.0;
const PAD: f32 = 36.0;
const COLUMN_GAP: f32 = 48.0;
const LABEL_W: f32 = 176.0;
const MAX_HEIGHT_FRACTION: f32 = 0.6;
const MODE_LABEL: &str = "Play mode";
const ACTION_W: f32 = 160.0;
const ACTION_H: f32 = 36.0;

#[derive(Clone, Debug, PartialEq)]
pub struct PanelRow {
    pub section: &'static str,
    pub label: String,
    pub value: String,
    pub action: Option<crate::playback_info::RowAction>,
}

pub fn flat_rows(info: &PlaybackInfo) -> Vec<PanelRow> {
    let mut out = Vec::new();
    for s in info.sections() {
        for r in &s.rows {
            if r.label == MODE_LABEL {
                continue;
            }
            out.push(PanelRow {
                section: s.title,
                label: r.label.clone(),
                value: r.value.clone(),
                action: r.action,
            });
        }
    }
    out
}

pub fn mode_text(info: &PlaybackInfo) -> &str {
    info.value_in("Playback", MODE_LABEL).unwrap_or("unknown")
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tone {
    Direct,
    Remux,
    Transcode,
    Unknown,
}

fn tone(mode: &str) -> Tone {
    match mode {
        "Direct play" => Tone::Direct,
        "Direct stream" => Tone::Remux,
        "Transcode" => Tone::Transcode,
        m if m.starts_with("Live") => Tone::Direct,
        _ => Tone::Unknown,
    }
}

fn tone_fill(t: Tone, accent: Color) -> Color {
    match t {
        Tone::Direct => accent,
        Tone::Remux => Hue::Remux.color(),
        Tone::Transcode => Hue::Notice.color(),
        Tone::Unknown => paper(0.8),
    }
}

const NARROW_BELOW: f32 = 1400.0;
const SINGLE_COLUMN_BELOW_SCALE: f32 = 0.5;
const NARROW_ROW_H: f32 = 84.0;
const NARROW_PAD: f32 = 24.0;

pub fn is_narrow(width: f32) -> bool {
    width < NARROW_BELOW
}

struct Column<'a> {
    sections: &'a [Section],
    narrow: bool,
}

impl Column<'_> {
    fn items(&self) -> Vec<Item<'_>> {
        let mut out = Vec::new();
        for s in self.sections {
            out.push(Item::Title(s.title));
            for r in &s.rows {
                if r.label == MODE_LABEL {
                    continue;
                }
                out.push(Item::Row(r, self.narrow));
            }
        }
        out
    }
}

enum Item<'a> {
    Title(&'static str),
    Row(&'a Row, bool),
}

impl Item<'_> {
    fn height(&self) -> f32 {
        match self {
            Item::Title(_) => TITLE_ROW_H,
            Item::Row(_, true) => NARROW_ROW_H,
            Item::Row(_, false) => ROW_H,
        }
    }
}

pub struct StatsHits {
    pub rect: Rect,
    pub rows: Vec<(usize, Rect)>,
    pub cols: Vec<Rect>,
}

pub fn panel_height(lay: &Layout, placed: &Placed, content_h: f32) -> f32 {
    let room =
        (placed.bar.y - 24.0 - lay.full.y.max(0.0) - 24.0).max(HEAD_H + FOOT_H + ROW_H * 3.0);
    let cap = (lay.full.h * MAX_HEIGHT_FRACTION).min(room);
    (HEAD_H + content_h + FOOT_H).min(cap)
}

fn column_height(col: &Column) -> f32 {
    col.items().iter().map(Item::height).sum()
}

fn flat_start(info: &PlaybackInfo, column: usize) -> usize {
    if column == 0 {
        return 0;
    }
    info.left
        .iter()
        .flat_map(|s| s.rows.iter())
        .filter(|r| r.label != MODE_LABEL)
        .count()
}

type Span = (f32, f32);

fn item_spans(col: &Column) -> (Vec<Span>, Vec<Span>) {
    let mut y = 0.0;
    let mut all = Vec::new();
    let mut rows = Vec::new();
    for it in col.items() {
        let h = it.height();
        all.push((y, h));
        if let Item::Row(..) = it {
            rows.push((y, h));
        }
        y += h;
    }
    (all, rows)
}

#[allow(clippy::too_many_arguments)]
pub fn paint_stats(
    p: &mut Painter,
    info: &PlaybackInfo,
    focus: Option<usize>,
    lay: &Layout,
    placed: &Placed,
    accent: Color,
    scroll: &[ListScroll; 2],
    reduced: bool,
    measure: &mut dyn FnMut(&str, &TextStyle) -> bool,
) -> StatsHits {
    let narrow = is_narrow(placed.bar.w);
    let single = lay.scale < SINGLE_COLUMN_BELOW_SCALE;
    let merged: Vec<Section> = info.left.iter().chain(info.right.iter()).cloned().collect();
    let left = Column {
        sections: if single { &merged } else { &info.left },
        narrow,
    };
    let right = Column {
        sections: if single { &[] } else { &info.right },
        narrow,
    };
    let content_h = column_height(&left).max(column_height(&right));
    let h = panel_height(lay, placed, content_h);
    let w = placed.bar.w;
    let rect = Rect::new(placed.bar.x, placed.bar.y - 24.0 - h, w, h);
    p.shadow(rect, 32.0, 50.0, Hue::Shadow.color().alpha(0.5), 0.0, 12.0);
    glass(p, rect, 32.0, 0.8);

    let mode = mode_text(info);
    let t = tone(mode);
    let mode_style = TextStyle::new(28.0, 700, ink()).lines(1);
    let pill_w = (mode.chars().count() as f32 * 15.5 + 56.0).min(w * 0.5);
    let pill = Rect::new(rect.right() - PAD - pill_w, rect.y + 24.0, pill_w, 52.0);
    p.fill(pill, 26.0, tone_fill(t, accent));
    p.text(
        pill.x,
        pill.y + (pill.h - 28.0 * 1.25) * 0.5,
        mode,
        mode_style.width(pill_w).align(TextAlign::Center),
    );
    p.text(
        rect.x + PAD,
        rect.y + 28.0,
        "Playback info",
        TextStyle::new(34.0, 700, txt(1.0))
            .width(w - PAD * 2.0 - pill_w - 24.0)
            .lines(1),
    );

    let pad = if narrow { NARROW_PAD } else { PAD };
    let body = Rect::new(
        rect.x + pad,
        rect.y + HEAD_H,
        w - pad * 2.0,
        h - HEAD_H - FOOT_H,
    );
    let col_w = if single {
        body.w
    } else {
        (body.w - COLUMN_GAP) * 0.5
    };
    let flat = flat_rows(info);
    let focus = focus.map(|f| f.min(flat.len().saturating_sub(1)));
    let left_len = if single { flat.len() } else { flat_start(info, 1) };
    let (focus_left, focus_right) = match focus {
        Some(f) if f < left_len => (Some(f), None),
        Some(f) => (None, Some(f - left_len)),
        None => (None, None),
    };
    let mut hits = Vec::new();
    let mut cols = Vec::new();
    for (n, (col, col_focus)) in [(&left, focus_left), (&right, focus_right)]
        .into_iter()
        .enumerate()
    {
        if single && n == 1 {
            cols.push(Rect::new(0.0, 0.0, 0.0, 0.0));
            continue;
        }
        let col_rect = Rect::new(
            body.x + n as f32 * (col_w + COLUMN_GAP),
            body.y,
            col_w,
            body.h,
        );
        let (all, rows) = item_spans(col);
        scroll[n].set_spans(all);
        let content = column_height(col);
        let max = (content - body.h).max(0.0);
        let span = col_focus.and_then(|f| rows.get(f).copied());
        let offset = scroll[n].follow_span(span, content, body.h, reduced);
        let base = flat_start(info, n);
        paint_column(p, col, col_rect, offset, col_focus, base, accent, &mut hits);
        if offset > 0.5 {
            fade_edge(p, col_rect, true);
        }
        if offset + body.h < column_height(col) - 0.5 {
            fade_edge(p, col_rect, false);
        }
        if max > 0.5 {
            let track = Rect::new(col_rect.right() - 6.0, col_rect.y, 4.0, col_rect.h);
            p.fill(track, 2.0, paper(0.12));
            let thumb_h = (col_rect.h * col_rect.h / (col_rect.h + max)).max(24.0);
            let thumb_y = track.y + (track.h - thumb_h) * (offset / max).clamp(0.0, 1.0);
            p.fill(Rect::new(track.x, thumb_y, track.w, thumb_h), 2.0, paper(0.55));
        }
        cols.push(col_rect);
    }

    let foot = Rect::new(
        rect.x + PAD,
        rect.bottom() - FOOT_H,
        w - PAD * 2.0,
        FOOT_H - 16.0,
    );
    p.fill(
        Rect::new(foot.x, foot.y - 6.0, foot.w, 1.5),
        0.0,
        paper(0.14),
    );
    let note = match focus.and_then(|f| flat.get(f)) {
        Some(r) if !r.value.is_empty() && value_truncated(r, col_w, narrow, measure) => {
            format!("{} {}", r.label, r.value).trim().to_string()
        }
        _ => "Up and down move through the rows. Back closes.".to_string(),
    };
    p.text(
        foot.x,
        foot.y + 8.0,
        &note,
        TextStyle::new(24.0, 500, txt(0.8)).width(foot.w).lines(2),
    );
    StatsHits { rect, rows: hits, cols }
}

fn value_style(color: Color, width: f32, narrow: bool) -> TextStyle {
    if narrow {
        return TextStyle::new(22.0, 600, color).width(width).lines(1);
    }
    TextStyle::new(26.0, 600, color)
        .width(width)
        .align(TextAlign::Right)
        .lines(1)
}

fn value_width(col_w: f32, labelled: bool, narrow: bool) -> f32 {
    if narrow {
        return col_w - 32.0;
    }
    if labelled {
        col_w - 32.0 - LABEL_W - 16.0
    } else {
        col_w - 32.0
    }
}

fn value_truncated(
    r: &PanelRow,
    col_w: f32,
    narrow: bool,
    measure: &mut dyn FnMut(&str, &TextStyle) -> bool,
) -> bool {
    measure(
        &r.value,
        &value_style(Hue::OsdText.color(), value_width(col_w, !r.label.is_empty(), narrow), narrow),
    )
}

#[allow(clippy::too_many_arguments)]
fn paint_column(
    p: &mut Painter,
    col: &Column,
    area: Rect,
    offset: f32,
    focus: Option<usize>,
    base: usize,
    accent: Color,
    hits: &mut Vec<(usize, Rect)>,
) {
    p.push_clip(area);
    let mut y = area.y - offset;
    let mut row_no = 0usize;
    for it in col.items() {
        let ih = it.height();
        match it {
            Item::Title(t) => {
                if y >= area.y - 0.5 && y + ih <= area.bottom() + 0.5 {
                    p.text(
                        area.x + 16.0,
                        y + 14.0,
                        t,
                        TextStyle::new(26.0, 700, accent.alpha(0.95))
                            .width(area.w - 32.0)
                            .lines(1),
                    );
                }
            }
            Item::Row(r, narrow) => {
                let rr = Rect::new(area.x, y, area.w, ih - 4.0);
                let visible = rr.y >= area.y - 0.5 && rr.bottom() <= area.bottom() + 0.5;
                if visible {
                    let f = focus == Some(row_no);
                    if f {
                        p.glow(rr, 14.0, 24.0, accent.alpha(0.35));
                        p.fill(rr, 14.0, paper(0.96));
                    }
                    let label_c = if f { ink().alpha(0.7) } else { txt(0.6) };
                    let value_c = if f { ink() } else { txt(0.96) };
                    let button_w = r.action.map_or(0.0, |_| ACTION_W + 16.0);
                    if let Some(action) = r.action {
                        let b = Rect::new(
                            rr.right() - 16.0 - ACTION_W,
                            if narrow { rr.bottom() - ACTION_H - 6.0 } else { rr.y + (rr.h - ACTION_H) * 0.5 },
                            ACTION_W,
                            ACTION_H,
                        );
                        p.fill(b, ACTION_H * 0.5, accent.alpha(if f { 1.0 } else { 0.85 }));
                        p.text(
                            b.x,
                            b.y + (b.h - 22.0 * 1.25) * 0.5,
                            action.label(),
                            TextStyle::new(22.0, 700, ink()).width(b.w).align(TextAlign::Center).lines(1),
                        );
                    }
                    if narrow {
                        p.text(
                            rr.x + 16.0,
                            rr.y + 6.0,
                            &r.label,
                            TextStyle::new(20.0, 500, label_c).width(rr.w - 32.0).lines(1),
                        );
                        let vw = value_width(area.w, true, true) - button_w;
                        p.text(
                            rr.x + 16.0,
                            rr.y + 40.0,
                            &r.value,
                            value_style(value_c, vw, true),
                        );
                        hits.push((base + row_no, rr));
                        row_no += 1;
                        y += ih;
                        continue;
                    }
                    p.text(
                        rr.x + 16.0,
                        rr.y + (rr.h - 24.0 * 1.25) * 0.5,
                        &r.label,
                        TextStyle::new(24.0, 500, label_c).width(LABEL_W).lines(1),
                    );
                    let vw = value_width(area.w, !r.label.is_empty(), false) - button_w;
                    p.text(
                        rr.right() - 16.0 - button_w - vw,
                        rr.y + (rr.h - 26.0 * 1.25) * 0.5,
                        &r.value,
                        value_style(value_c, vw, false),
                    );
                    hits.push((base + row_no, rr));
                }
                row_no += 1;
            }
        }
        y += ih;
    }
    p.pop_clip();
}

fn fade_edge(p: &mut Painter, area: Rect, top: bool) {
    let h = 28.0;
    let r = if top {
        Rect::new(area.x, area.y, area.w, h)
    } else {
        Rect::new(area.x, area.bottom() - h, area.w, h)
    };
    let (from, to) = if top {
        (ink().alpha(0.7), ink().alpha(0.0))
    } else {
        (ink().alpha(0.0), ink().alpha(0.7))
    };
    p.gradient(r, 0.0, from, to, 180.0);
}
