use glass_bench_core::geom::{Color, Rect};
use glass_bench_render::{Painter, TextStyle};
use glass_bench_ui::{
    CaptionSpec, ChipState, SeekSpec, bubble, bubble_rect, caption, chip, chip_label, seek_bar,
    seek_times,
};

use crate::layout::Layout;
use crate::overlay::{Focus, Menu};
use crate::overlay_view::{
    BAR_PAD, Placed, Subtitle, TAB_GAP, TAB_H, TIME_W, View, bubble_crop, clock,
};
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui::{self, ink};

const TIME_GAP: f32 = 12.0;
const TIME_SIZE: f32 = 26.0;
const TAB_SIZE: f32 = 26.0;
const TAB_PAD: f32 = 56.0;
const BUBBLE_LABEL_H: f32 = 56.0;
const BUBBLE_SIZE: f32 = 30.0;
const BUBBLE_LIFT: f32 = 20.0;

pub fn plate_opacity(sub: &Subtitle) -> f32 {
    if sub.background && sub.opacity > 0.01 {
        sub.opacity
    } else {
        0.0
    }
}

pub fn title_side(v: &View, caption: Option<String>) -> Option<String> {
    caption.or_else(|| v.end_clock.map(|e| format!("Ends {e}")))
}

pub fn show_title(st: &mut Stage, p: &mut Painter, v: &View, at: Rect, caption: Option<String>) {
    let side = title_side(v, caption);
    st.bar_text
        .title(ui::look(), p, at, &v.session.title, side.as_deref());
}

pub fn show_seek(
    st: &mut Stage,
    p: &mut Painter,
    v: &View,
    placed: &Placed,
    accent: Color,
) -> Rect {
    show_seek_style(st, p, v, placed, accent, TV_SEEK, &ui::skin())
}

#[derive(Clone, Copy)]
pub struct SeekStyle {
    pub time_size: f32,
    pub time_w: f32,
    pub time_gap: f32,
}

pub const TV_SEEK: SeekStyle = SeekStyle {
    time_size: TIME_SIZE,
    time_w: TIME_W,
    time_gap: TIME_GAP,
};

pub fn show_seek_style(
    st: &mut Stage,
    p: &mut Painter,
    v: &View,
    placed: &Placed,
    accent: Color,
    style: SeekStyle,
    skin: &glass_bench_ui::Skin,
) -> Rect {
    let s = v.session;
    let seek = placed.seek;
    let dur = s.duration.max(0.0);
    let shown = v.overlay.scrub.unwrap_or(s.position);
    let frac = |t: f64| {
        if dur > 0.0 {
            (t / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    };
    let marks: Vec<f32> = s
        .chapters
        .iter()
        .filter(|c| c.start_secs > 1.0 && c.start_secs < dur - 1.0)
        .map(|c| frac(c.start_secs))
        .collect();
    let knob = seek_bar(
        p,
        skin,
        seek,
        &SeekSpec {
            shown: frac(shown),
            marks: &marks,
            accent,
            focus: v.overlay.focus == Focus::Seek,
        },
    );
    let remaining = format!("-{}", clock((dur - shown).max(0.0)));
    seek_times(
        p,
        skin,
        seek,
        &clock(shown),
        &remaining,
        style.time_size,
        style.time_w,
        style.time_gap,
    );
    if v.overlay.scrub.is_some() {
        show_bubble(st, p, v, seek, placed.bar, knob.x + knob.w * 0.5, shown);
    }
    knob
}

fn show_bubble(
    st: &mut Stage,
    p: &mut Painter,
    v: &View,
    seek: Rect,
    bar: Rect,
    knob_x: f32,
    shown: f64,
) {
    let skin = ui::skin();
    let label = clock(shown);
    let style = TextStyle::new(BUBBLE_SIZE, skin.theme.type_scale.bold, ink());
    let tw = st.r.measure_text(&label, &style).width;
    let crop = v.thumb.and_then(|tp| bubble_crop(st, tp, shown));
    let (img_w, img_h) = crop.as_ref().map_or((0.0, 0.0), |c| c.size);
    let w = (tw + 48.0).max(img_w + 16.0);
    let h = BUBBLE_LABEL_H + if img_h > 0.0 { img_h + 8.0 } else { 0.0 };
    let rect = bubble_rect(seek, bar.y, knob_x, w, h, BUBBLE_LIFT);
    bubble(p, &skin, rect, &label, BUBBLE_LABEL_H, BUBBLE_SIZE);
    if let Some(c) = crop {
        glass_bench_ui::bubble_thumb(
            p,
            rect,
            glass_bench_ui::BubbleThumb {
                tex: c.tex,
                size: c.size,
                uv: Rect::new(c.uv[0], c.uv[1], c.uv[2] - c.uv[0], c.uv[3] - c.uv[1]),
                tint: Hue::Image.color(),
            },
        );
    }
}

pub struct TabStyle {
    pub h: f32,
    pub size: f32,
    pub pad: f32,
    pub gap: f32,
    pub side: f32,
    pub below: f32,
}

pub const TV_TABS: TabStyle = TabStyle {
    h: TAB_H,
    size: TAB_SIZE,
    pad: TAB_PAD,
    gap: TAB_GAP,
    side: BAR_PAD,
    below: 24.0,
};

pub fn show_tabs(
    st: &mut Stage,
    p: &mut Painter,
    v: &View,
    open: Menu,
    placed: &Placed,
    accent: Color,
) -> Vec<(Menu, Rect)> {
    show_tabs_style(st, p, v, open, placed, accent, TV_TABS)
}

pub fn show_tabs_style(
    st: &mut Stage,
    p: &mut Painter,
    v: &View,
    open: Menu,
    placed: &Placed,
    accent: Color,
    style: TabStyle,
) -> Vec<(Menu, Rect)> {
    let skin = ui::skin();
    let text = TextStyle::new(style.size, skin.theme.type_scale.bold, ink()).lines(1);
    let y = placed.bar.y - style.below - style.h;
    let mut x = placed.bar.x + style.side;
    let focused = match v.overlay.focus {
        Focus::Tabs(m) => Some(m),
        _ => None,
    };
    let mut out = Vec::new();
    for tab in &v.info_tabs {
        let label = tab.tab_label();
        let w = st.r.measure_text(label, &text).width + style.pad;
        let r = Rect::new(x, y, w, style.h);
        let state = if focused == Some(*tab) {
            ChipState::Focus
        } else if *tab == open {
            ChipState::Open
        } else {
            ChipState::Rest
        };
        chip(p, &skin, r, state, accent);
        chip_label(p, &skin, r, label, style.size, state);
        out.push((*tab, r));
        x += w + style.gap;
    }
    out
}

pub fn show_subtitle(
    st: &mut Stage,
    p: &mut Painter,
    sub: &Subtitle,
    lay: &Layout,
    bar_lift: f32,
    bar_up: bool,
) {
    let w = (lay.col_w() * 0.8).min(1500.0);
    let size = sub.size.clamp(24.0, 72.0);
    let lift = if bar_up { bar_lift } else { 0.0 };
    let bottom = lay.h - 96.0 - sub.lines_from_bottom * size - lift;
    caption(
        &mut st.r,
        p,
        &ui::skin(),
        &CaptionSpec {
            text: &sub.text,
            size,
            weight: 600,
            color: Hue::Subtitle.color(),
            x: (lay.w - w) * 0.5,
            w,
            bottom,
            lines: 3,
            plate: plate_opacity(sub),
        },
    );
}
