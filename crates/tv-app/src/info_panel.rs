use glass_bench_core::scroll::Axis;
use glass_bench_render::{Painter, TextStyle};
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, SurfaceStyle, Tree};
use tv_core::geom::{Color, Rect};

use crate::layout::Layout;
use crate::list_scroll::ListScroll;
use crate::overlay_view::Placed;
use crate::page_head::rgb;
use crate::pane::Pane;
use crate::playback_info::{PlaybackInfo, Row, Section};
use crate::theme::Hue;
use crate::ui;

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
const FADE: f32 = 28.0;
const PANEL: Id = Id::new("stats-panel");
const ROW: Id = Id::new("stats-row");
const COLUMN: Id = Id::new("stats-column");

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
        Tone::Unknown => ui::paper(0.8),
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

fn value_style(width: f32) -> TextStyle {
    let scale = ui::theme().type_scale;
    TextStyle::new(scale.hint, scale.regular, ui::paper(1.0))
        .width(width)
        .lines(1)
}

fn value_truncated(
    r: &PanelRow,
    col_w: f32,
    narrow: bool,
    measure: &mut dyn FnMut(&str, &TextStyle) -> bool,
) -> bool {
    measure(
        &r.value,
        &value_style(value_width(col_w, !r.label.is_empty(), narrow)),
    )
}

pub struct StatsSpec<'a> {
    pub info: &'a PlaybackInfo,
    pub focus: Option<usize>,
    pub rect: Rect,
    pub accent: Color,
    pub scroll: &'a [ListScroll; 2],
    pub reduced: bool,
    pub single: bool,
    pub narrow: bool,
}

struct Frame<'a> {
    cols: [Column<'a>; 2],
    offsets: [f32; 2],
    focus_in: [Option<usize>; 2],
    base: [usize; 2],
    col_w: f32,
    pad: f32,
    body_h: f32,
    note: String,
    mode: &'a str,
    accent: Color,
}

fn build_row(t: &mut Tree, n: usize, r: &Row, narrow: bool, col_w: f32, focused: bool) {
    let button_w = r.action.map_or(0.0, |_| ACTION_W + 16.0);
    let ih = if narrow { NARROW_ROW_H } else { ROW_H };
    t.list_row(ROW.index(n as u32))
        .w(col_w)
        .h(ih - 4.0)
        .gap(Space::Sm)
        .pad_xy(Space::Sm, Space::None);
    if narrow {
        t.col()
            .flex(1.0)
            .align(Align::Start)
            .gap(Space::None)
            .max_w(col_w - 32.0 - button_w);
        t.label(&r.label).role(Role::Hint).dim().wrap_lines(1);
        t.label(&r.value).role(Role::Body).wrap_lines(1);
        t.end();
    } else {
        if !r.label.is_empty() {
            t.label(&r.label)
                .role(Role::Hint)
                .dim()
                .w(LABEL_W)
                .wrap_lines(1);
        }
        t.spacer().flex(1.0);
        let vw = value_width(col_w, !r.label.is_empty(), false) - button_w;
        t.label(&r.value)
            .role(Role::Body)
            .max_w(vw)
            .wrap_lines(1);
    }
    if let Some(action) = r.action {
        let b = t
            .badge(action.label())
            .role(Role::Hint)
            .w(ACTION_W)
            .h(ACTION_H);
        if !focused {
            b.alpha(0.85);
        }
    }
    t.end();
    t.spacer().flex(0.0).h(4.0);
}

fn build_column(t: &mut Tree, idx: usize, f: &Frame) {
    let col = &f.cols[idx];
    t.scroll(COLUMN.index(idx as u32))
        .w(f.col_w)
        .h(f.body_h)
        .scroll_offset(f.offsets[idx]);
    t.col().gap(Space::None).align(Align::Stretch);
    let mut row_no = 0usize;
    let mut y = 0.0f32;
    let (top, bottom) = (f.offsets[idx] - 0.5, f.offsets[idx] + f.body_h + 0.5);
    for it in col.items() {
        let ih = it.height();
        let inside = y >= top && y + ih <= bottom;
        y += ih;
        match it {
            Item::Title(_) if !inside => {
                t.spacer().flex(0.0).h(ih);
            }
            Item::Title(title) => {
                t.row().h(TITLE_ROW_H).w(f.col_w).align(Align::Center);
                t.spacer().flex(0.0).w(16.0);
                t.label(title)
                    .role(Role::Body)
                    .tint(f.accent_rgb())
                    .w(f.col_w - 32.0)
                    .wrap_lines(1);
                t.end();
            }
            Item::Row(..) if !inside => {
                t.spacer().flex(0.0).h(ih);
                row_no += 1;
            }
            Item::Row(r, narrow) => {
                let focused = f.focus_in[idx] == Some(row_no);
                build_row(t, f.base[idx] + row_no, r, narrow, f.col_w, focused);
                row_no += 1;
            }
        }
    }
    t.end();
    t.end();
}

impl Frame<'_> {
    fn accent_rgb(&self) -> u32 {
        rgb(self.accent)
    }
}

#[derive(Default)]
pub struct InfoPanel {
    pane: Pane,
}

pub struct Shape {
    pub rect: Rect,
    pub single: bool,
    pub narrow: bool,
}

pub fn shape(info: &PlaybackInfo, lay: &Layout, placed: &Placed) -> Shape {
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
    Shape {
        rect: Rect::new(placed.bar.x, placed.bar.y - 24.0 - h, placed.bar.w, h),
        single,
        narrow,
    }
}

impl InfoPanel {
    pub fn step(&mut self, dt: f32) {
        self.pane.step(dt);
    }

    pub fn show(
        &mut self,
        p: &mut Painter,
        s: &StatsSpec,
        measure: &mut dyn FnMut(&str, &TextStyle) -> bool,
    ) -> StatsHits {
        let info = s.info;
        let rect = s.rect;
        let merged: Vec<Section> = info.left.iter().chain(info.right.iter()).cloned().collect();
        let left = Column {
            sections: if s.single { &merged } else { &info.left },
            narrow: s.narrow,
        };
        let right = Column {
            sections: if s.single { &[] } else { &info.right },
            narrow: s.narrow,
        };
        let pad = if s.narrow { NARROW_PAD } else { PAD };
        let body_h = rect.h - HEAD_H - FOOT_H;
        let body_w = rect.w - pad * 2.0;
        let col_w = if s.single {
            body_w
        } else {
            (body_w - COLUMN_GAP) * 0.5
        };
        let flat = flat_rows(info);
        let focus = s.focus.map(|f| f.min(flat.len().saturating_sub(1)));
        let left_len = if s.single {
            flat.len()
        } else {
            flat_start(info, 1)
        };
        let focus_in = match focus {
            Some(f) if f < left_len => [Some(f), None],
            Some(f) => [None, Some(f - left_len)],
            None => [None, None],
        };
        let mut offsets = [0.0f32; 2];
        let mut contents = [0.0f32; 2];
        for (n, col) in [&left, &right].into_iter().enumerate() {
            if s.single && n == 1 {
                continue;
            }
            let (all, rows) = item_spans(col);
            s.scroll[n].set_spans(all);
            contents[n] = column_height(col);
            let span = focus_in[n].and_then(|f| rows.get(f).copied());
            offsets[n] = s.scroll[n].follow_span(span, contents[n], body_h, s.reduced);
        }
        let note = match focus.and_then(|f| flat.get(f)) {
            Some(r) if !r.value.is_empty() && value_truncated(r, col_w, s.narrow, measure) => {
                format!("{} {}", r.label, r.value).trim().to_string()
            }
            _ => "Up and down move through the rows. Back closes.".to_string(),
        };
        let mode = mode_text(info);
        let frame = Frame {
            cols: [left, right],
            offsets,
            focus_in,
            base: [0, flat_start(info, 1)],
            col_w,
            pad,
            body_h,
            note,
            mode,
            accent: s.accent,
        };
        self.layout_and_draw(p, s, &frame, &contents, flat.len())
    }

    fn layout_and_draw(
        &mut self,
        p: &mut Painter,
        s: &StatsSpec,
        f: &Frame,
        contents: &[f32; 2],
        total: usize,
    ) -> StatsHits {
        let rect = s.rect;
        let glass = SurfaceStyle::new(glass_stack(&ui::theme(), 0.8));
        let mode_fill = rgb(tone_fill(tone(f.mode), s.accent));
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .id(PANEL)
                .effects(glass)
                .w(rect.w)
                .h(rect.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Start);
            t.row().w(rect.w).h(HEAD_H).align(Align::Center);
            t.spacer().flex(0.0).w(PAD);
            t.label("Playback info")
                .role(Role::Title)
                .w((rect.w - PAD * 2.0 - 260.0).max(120.0))
                .wrap_lines(1);
            t.spacer().flex(1.0);
            t.badge(f.mode).tint(mode_fill).max_w(rect.w * 0.5);
            t.spacer().flex(0.0).w(PAD);
            t.end();
            t.row().w(rect.w).h(f.body_h).align(Align::Start);
            t.spacer().flex(0.0).w(f.pad);
            build_column(t, 0, f);
            if !s.single {
                t.spacer().flex(0.0).w(COLUMN_GAP);
                build_column(t, 1, f);
            }
            t.end();
            t.row().w(rect.w).h(FOOT_H).align(Align::Start);
            t.spacer().flex(0.0).w(PAD);
            t.label(&f.note)
                .role(Role::Hint)
                .dim()
                .w(rect.w - PAD * 2.0)
                .wrap_lines(2);
            t.end();
            t.end();
        };
        if let Some(i) = s.focus {
            let flat = i.min(total.saturating_sub(1));
            self.pane.ui.set_focus(ROW.index(flat as u32));
        }
        self.pane.run(p, rect, s.reduced, &mut build);
        let skin = ui::skin();
        let mut rows = Vec::new();
        let mut cols = Vec::new();
        for n in 0..2 {
            if s.single && n == 1 {
                cols.push(Rect::new(0.0, 0.0, 0.0, 0.0));
                continue;
            }
            let at = self.pane.ui.responses.get(COLUMN.index(n as u32)).rect;
            let area = Rect::new(rect.x + at.x, rect.y + at.y, at.w, at.h);
            let sc = s.scroll[n].scroller();
            if f.offsets[n] > 0.5 {
                glass_bench_ui::edge_fades(
                    p,
                    &skin,
                    area,
                    Axis::Vertical,
                    f.offsets[n],
                    (contents[n] - f.body_h).max(0.0),
                    FADE,
                );
            }
            if contents[n] - f.body_h > 0.5 {
                glass_bench_ui::scroll_bar(p, &skin, area, Axis::Vertical, &sc, 1.0);
            }
            drop(sc);
            let count = f.cols[n]
                .items()
                .iter()
                .filter(|it| matches!(it, Item::Row(..)))
                .count();
            for k in 0..count {
                let idx = f.base[n] + k;
                let r = self.pane.ui.responses.get(ROW.index(idx as u32)).rect;
                if r.w <= 0.0 {
                    continue;
                }
                let abs = Rect::new(rect.x + r.x, rect.y + r.y, r.w, r.h);
                if abs.y >= area.y - 0.5 && abs.bottom() <= area.bottom() + 0.5 {
                    rows.push((idx, abs));
                }
            }
            cols.push(area);
        }
        StatsHits { rect, rows, cols }
    }
}
