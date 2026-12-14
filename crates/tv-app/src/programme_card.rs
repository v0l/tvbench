use glass_bench_render::{Painter, TextStyle};
use tv_core::epg::EpgChannel;
use tv_core::geom::Rect;

use crate::live::ProgrammeInfo;
use crate::live_paint::{logo_tile, progress_bar};
use crate::stage::Stage;
use crate::ui::{self, paper, txt};

pub const CARD_H: f32 = 206.0;
pub const CARD_H_STACKED: f32 = 258.0;
pub const PANEL_BACK_W: f32 = 150.0;
pub const PANEL_BACK_H: f32 = 56.0;
const PAD: f32 = 28.0;

pub fn card_height(stacked: bool) -> f32 {
    if stacked { CARD_H_STACKED } else { CARD_H }
}

fn channel_of(info: &ProgrammeInfo) -> EpgChannel {
    EpgChannel::new(
        info.id.clone(),
        info.number.parse().unwrap_or(0),
        &info.name,
    )
}

pub fn draw_programme_summary(p: &mut Painter, r: Rect, info: &ProgrammeInfo, stacked: bool, alpha: f32) {
    if alpha <= 0.01 {
        return;
    }
    p.push_alpha(alpha);
    ui::glass(p, r, 36.0, 0.58);
    let c = channel_of(info);
    let (tx, mut y, tw);
    if stacked {
        let tile = Rect::new(r.x + PAD, r.y + 20.0, 64.0, 64.0);
        logo_tile(p, tile, &c);
        p.text(
            tile.right() + 20.0,
            tile.y + 14.0,
            &info.channel_line(),
            TextStyle::new(32.0, 700, txt(1.0))
                .width(r.right() - tile.right() - 20.0 - PAD)
                .lines(1),
        );
        tx = r.x + PAD;
        y = tile.bottom() + 14.0;
        tw = r.w - PAD * 2.0;
    } else {
        logo_tile(p, Rect::new(r.x + PAD, r.y + 24.0, 84.0, 84.0), &c);
        tx = r.x + PAD + 84.0 + 24.0;
        tw = r.w - (tx - r.x) - PAD;
        p.text(
            tx,
            r.y + 18.0,
            &info.channel_line(),
            TextStyle::new(30.0, 700, txt(0.8)).width(tw).lines(1),
        );
        y = r.y + 58.0;
    }
    p.text(
        tx,
        y,
        &info.now_text(),
        TextStyle::new(30.0, 700, txt(1.0)).width(tw).lines(1),
    );
    y += 44.0;
    if let Some(f) = info.fraction {
        progress_bar(p, Rect::new(tx, y, tw, 8.0), f, paper(0.9), paper(0.22));
    }
    y += 18.0;
    if let Some(t) = info.times_text() {
        p.text(
            tx,
            y,
            &t,
            TextStyle::new(24.0, 500, txt(0.75)).width(tw).lines(1),
        );
    }
    y += 34.0;
    if let Some(n) = info.next_text() {
        p.text(
            tx,
            y,
            &n,
            TextStyle::new(24.0, 400, txt(0.62)).width(tw).lines(1),
        );
    }
    p.pop_alpha();
}

pub struct PanelHits {
    pub rect: Rect,
    pub back: Rect,
}

pub fn panel_rect(st: &mut Stage, info: &ProgrammeInfo, bar: Rect, top: f32, w_max: f32) -> Rect {
    let w = bar.w.min(w_max);
    let inner = w - PAD * 2.0;
    let room = (bar.y - 24.0 - top).max(320.0);
    let mut h = 28.0 + 40.0 + 20.0 + 44.0 + 30.0 + 20.0;
    if let Some(n) = &info.now
        && !n.description.is_empty()
    {
        let style = TextStyle::new(26.0, 400, txt(0.85)).width(inner).lines(6);
        h += st.r.measure_text(&n.description, &style).height + 16.0;
    }
    if info.next.is_some() {
        h += 40.0;
    }
    if info.after.is_some() {
        h += 40.0;
    }
    h += 16.0 + PANEL_BACK_H + 20.0;
    let h = h.min(room);
    Rect::new(bar.x, bar.y - 24.0 - h, w, h)
}

pub fn paint_panel(p: &mut Painter, rect: Rect, info: &ProgrammeInfo, accent: tv_core::geom::Color) -> PanelHits {
    p.shadow(rect, 32.0, 50.0, crate::theme::Hue::Shadow.color().alpha(0.5), 0.0, 12.0);
    ui::glass(p, rect, 32.0, 0.8);
    let inner = rect.w - PAD * 2.0;
    let x = rect.x + PAD;
    let mut y = rect.y + 24.0;
    p.text(
        x,
        y,
        &info.channel_line(),
        TextStyle::new(32.0, 700, txt(1.0)).width(inner).lines(1),
    );
    y += 48.0;
    p.text(
        x,
        y,
        &info.now_text(),
        TextStyle::new(30.0, 700, txt(1.0)).width(inner).lines(2),
    );
    y += 44.0;
    if let Some(f) = info.fraction {
        progress_bar(p, Rect::new(x, y, inner, 8.0), f, paper(0.9), paper(0.22));
    }
    y += 18.0;
    if let Some(t) = info.times_text() {
        p.text(
            x,
            y,
            &t,
            TextStyle::new(24.0, 500, txt(0.75)).width(inner).lines(1),
        );
    }
    y += 38.0;
    let back = Rect::new(
        rect.right() - PAD - PANEL_BACK_W,
        rect.bottom() - 20.0 - PANEL_BACK_H,
        PANEL_BACK_W,
        PANEL_BACK_H,
    );
    let foot = back.y - 12.0;
    if let Some(n) = &info.now
        && !n.description.is_empty()
    {
        let room = (foot - y - 80.0).max(0.0);
        let lines = ((room / 33.0).floor() as usize).clamp(0, 6);
        if lines > 0 {
            p.text(
                x,
                y,
                &n.description,
                TextStyle::new(26.0, 400, txt(0.85)).width(inner).lines(lines),
            );
            y += lines as f32 * 33.0 + 16.0;
        }
    }
    for line in [info.next_text(), info.after_text()].into_iter().flatten() {
        if y + 32.0 > foot {
            break;
        }
        p.text(
            x,
            y,
            &line,
            TextStyle::new(26.0, 500, txt(0.7)).width(inner - PANEL_BACK_W - 24.0).lines(1),
        );
        y += 40.0;
    }
    p.glow(back, PANEL_BACK_H * 0.5, 40.0, accent.alpha(0.5));
    p.fill(back, PANEL_BACK_H * 0.5, paper(0.96));
    p.text(
        back.x,
        back.y + (back.h - 28.0 * 1.25) * 0.5,
        "Back",
        TextStyle::new(28.0, 700, ui::ink())
            .width(back.w)
            .align(glass_bench_render::TextAlign::Center)
            .lines(1),
    );
    PanelHits { rect, back }
}

pub fn paint_lines(p: &mut Painter, x: f32, mut y: f32, w: f32, info: &ProgrammeInfo, big: bool) -> f32 {
    let (a, b, c) = if big { (30.0, 26.0, 26.0) } else { (26.0, 22.0, 22.0) };
    p.text(
        x,
        y,
        &info.now_text(),
        TextStyle::new(a, 600, txt(0.95)).width(w).lines(2),
    );
    y += a * 1.5;
    if let Some(f) = info.fraction {
        progress_bar(p, Rect::new(x, y, w.min(760.0), 8.0), f, paper(0.9), paper(0.22));
    }
    y += 18.0;
    if let Some(t) = info.times_text() {
        p.text(x, y, &t, TextStyle::new(b, 500, txt(0.75)).width(w).lines(1));
    }
    y += b * 1.5;
    if let Some(n) = info.next_text() {
        p.text(x, y, &n, TextStyle::new(c, 400, txt(0.62)).width(w).lines(1));
        y += c * 1.5;
    }
    y
}
