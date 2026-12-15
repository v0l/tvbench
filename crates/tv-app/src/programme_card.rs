use glass_bench_render::{Painter, TextStyle};
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, SurfaceStyle, Tree};
use tv_core::epg::EpgChannel;
use tv_core::geom::Rect;

use crate::live::ProgrammeInfo;
use crate::live_paint::channel_tile_color;
use crate::page_head::rgb;
use crate::pane::Pane;
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui;

pub const CARD_H: f32 = 206.0;
pub const CARD_H_STACKED: f32 = 258.0;
pub const PANEL_BACK_W: f32 = 150.0;
pub const PANEL_BACK_H: f32 = 56.0;
const PAD: f32 = 28.0;
const PROGRESS_H: f32 = 8.0;
const BACK: Id = Id::new("programme-back");
const LINE_H: f32 = 35.0;
const SMALL_PX: f32 = 24.0;
const PANEL_LINE_PX: f32 = 26.0;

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

fn logo(t: &mut Tree, c: &EpgChannel, size: f32) {
    t.tile(&c.initials())
        .tint(rgb(channel_tile_color(c)))
        .scaled()
        .w(size)
        .h(size);
}

fn progress(t: &mut Tree, fraction: Option<f32>, w: f32) {
    t.row().w(w).h(26.0).align(Align::Center);
    if let Some(f) = fraction {
        t.progress(f).w(w).h(PROGRESS_H);
    }
    t.end();
}

fn row_h(t: &mut Tree, h: f32, w: f32) {
    t.row().w(w).h(h).align(Align::Center);
}

#[derive(Default)]
pub struct ProgrammeCard {
    summary: Pane,
    panel: Pane,
    lines: Pane,
}

pub struct PanelHits {
    pub rect: Rect,
    pub back: Rect,
}

fn description_lines(rect: Rect, info: &ProgrammeInfo) -> usize {
    let after = [info.next_text(), info.after_text()]
        .iter()
        .flatten()
        .count();
    let fixed = 24.0 + 48.0 + 48.0 + 26.0 + 36.0 + after as f32 * 40.0 + 16.0 + PANEL_BACK_H + 20.0;
    (((rect.h - fixed) / LINE_H).floor().max(0.0) as usize).min(6)
}

impl ProgrammeCard {
    pub fn step(&mut self, dt: f32) {
        self.summary.step(dt);
        self.panel.step(dt);
        self.lines.step(dt);
    }

    pub fn summary(
        &mut self,
        p: &mut Painter,
        r: Rect,
        info: &ProgrammeInfo,
        stacked: bool,
        alpha: f32,
    ) {
        if alpha <= 0.01 {
            return;
        }
        let c = channel_of(info);
        let glass = SurfaceStyle::new(glass_stack(&ui::theme(), 0.58));
        let tw = if stacked {
            r.w - PAD * 2.0
        } else {
            r.w - PAD * 2.0 - 84.0 - 24.0
        };
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass)
                .w(r.w)
                .h(r.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Start);
            if stacked {
                t.spacer().flex(0.0).h(20.0);
                row_h(t, 64.0, r.w);
                t.spacer().flex(0.0).w(PAD);
                logo(t, &c, 64.0);
                t.spacer().flex(0.0).w(20.0);
                t.label(&info.channel_line())
                    .role(Role::Title)
                    .w(r.w - PAD * 2.0 - 84.0)
                    .wrap_lines(1);
                t.end();
                t.spacer().flex(0.0).h(10.0);
                body(t, info, tw, PAD);
            } else {
                row_h(t, r.h, r.w);
                t.spacer().flex(0.0).w(PAD);
                logo(t, &c, 84.0);
                t.spacer().flex(0.0).w(24.0);
                t.col().w(tw).align(Align::Start).gap(Space::None);
                t.label(&info.channel_line())
                    .role(Role::Body)
                    .dim()
                    .w(tw)
                    .wrap_lines(1);
                body(t, info, tw, 0.0);
                t.end();
                t.end();
            }
            t.end();
        };
        p.push_alpha(alpha);
        self.summary.run(p, r, false, &mut build);
        p.pop_alpha();
    }

    pub fn panel(&mut self, p: &mut Painter, rect: Rect, info: &ProgrammeInfo) -> PanelHits {
        let glass = SurfaceStyle::new(glass_stack(&ui::theme(), 0.8));
        let inner = rect.w - PAD * 2.0;
        let lines = description_lines(rect, info);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass)
                .w(rect.w)
                .h(rect.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Start);
            t.spacer().flex(0.0).h(24.0);
            for (h, text, role, max) in [
                (48.0, info.channel_line(), Role::Title, 1),
                (48.0, info.now_text(), Role::Title, 1),
            ] {
                row_h(t, h, rect.w);
                t.spacer().flex(0.0).w(PAD);
                t.label(&text).role(role).w(inner).wrap_lines(max);
                t.end();
            }
            row_h(t, 26.0, rect.w);
            t.spacer().flex(0.0).w(PAD);
            if let Some(f) = info.fraction {
                t.progress(f).w(inner).h(PROGRESS_H);
            }
            t.end();
            if let Some(times) = info.times_text() {
                row_h(t, 36.0, rect.w);
                t.spacer().flex(0.0).w(PAD);
                t.label(&times)
                    .role(Role::Hint)
                    .text_size(SMALL_PX)
                    .dim()
                    .w(inner)
                    .wrap_lines(1);
                t.end();
            }
            if let Some(n) = &info.now
                && !n.description.is_empty()
                && lines > 0
            {
                row_h(t, lines as f32 * LINE_H + 16.0, rect.w);
                t.spacer().flex(0.0).w(PAD);
                t.label(&n.description)
                    .role(Role::Body)
                    .text_size(PANEL_LINE_PX)
                    .w(inner)
                    .wrap_lines(lines);
                t.end();
            }
            for line in [info.next_text(), info.after_text()].into_iter().flatten() {
                row_h(t, 40.0, rect.w);
                t.spacer().flex(0.0).w(PAD);
                t.label(&line)
                    .role(Role::Hint)
                    .text_size(PANEL_LINE_PX)
                    .dim()
                    .w(inner - PANEL_BACK_W - 24.0)
                    .wrap_lines(1);
                t.end();
            }
            t.spacer().flex(1.0);
            row_h(t, PANEL_BACK_H, rect.w);
            t.spacer().flex(1.0);
            t.button(BACK, "Back").w(PANEL_BACK_W).h(PANEL_BACK_H);
            t.spacer().flex(0.0).w(PAD);
            t.end();
            t.spacer().flex(0.0).h(20.0);
            t.end();
        };
        self.panel.ui.set_focus(BACK);
        p.shadow(rect, 32.0, 50.0, Hue::Shadow.color().alpha(0.5), 0.0, 12.0);
        self.panel.run(p, rect, false, &mut build);
        let r = self.panel.ui.responses.get(BACK).rect;
        PanelHits {
            rect,
            back: Rect::new(rect.x + r.x, rect.y + r.y, r.w, r.h),
        }
    }

    pub fn lines(
        &mut self,
        p: &mut Painter,
        at: (f32, f32),
        w: f32,
        info: &ProgrammeInfo,
        big: bool,
    ) -> f32 {
        let now_h = if big { 48.0 } else { 40.0 };
        let total = now_h
            + 26.0
            + 36.0
            + if info.next_text().is_some() {
                36.0
            } else {
                0.0
            };
        let area = Rect::new(at.0, at.1, w, total);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().w(w).align(Align::Start).gap(Space::None);
            let (now_px, small_px) = if big { (30.0, 26.0) } else { (26.0, 22.0) };
            row_h(t, now_h, w);
            t.label(&info.now_text())
                .role(Role::Title)
                .text_size(now_px)
                .w(w)
                .wrap_lines(1);
            t.end();
            progress(t, info.fraction, w.min(760.0));
            if let Some(times) = info.times_text() {
                row_h(t, 36.0, w);
                t.label(&times)
                    .role(Role::Hint)
                    .text_size(small_px)
                    .dim()
                    .w(w)
                    .wrap_lines(1);
                t.end();
            }
            if let Some(n) = info.next_text() {
                row_h(t, 36.0, w);
                t.label(&n)
                    .role(Role::Hint)
                    .text_size(small_px)
                    .dim()
                    .w(w)
                    .wrap_lines(1);
                t.end();
            }
            t.end();
        };
        self.lines.run(p, area, false, &mut build);
        at.1 + total
    }
}

fn body(t: &mut Tree, info: &ProgrammeInfo, tw: f32, indent: f32) {
    let row = |t: &mut Tree, h: f32| {
        row_h(t, h, tw + indent);
        if indent > 0.0 {
            t.spacer().flex(0.0).w(indent);
        }
    };
    row(t, 44.0);
    t.label(&info.now_text())
        .role(Role::Title)
        .w(tw)
        .wrap_lines(1);
    t.end();
    progress_row(t, info.fraction, tw, indent);
    if let Some(times) = info.times_text() {
        row(t, 34.0);
        t.label(&times)
            .role(Role::Hint)
            .text_size(SMALL_PX)
            .dim()
            .w(tw)
            .wrap_lines(1);
        t.end();
    }
    if let Some(n) = info.next_text() {
        row(t, 34.0);
        t.label(&n)
            .role(Role::Hint)
            .text_size(SMALL_PX)
            .dim()
            .w(tw)
            .wrap_lines(1);
        t.end();
    }
}

fn progress_row(t: &mut Tree, fraction: Option<f32>, tw: f32, indent: f32) {
    row_h(t, 26.0, tw + indent);
    if indent > 0.0 {
        t.spacer().flex(0.0).w(indent);
    }
    if let Some(f) = fraction {
        t.progress(f).w(tw).h(PROGRESS_H);
    }
    t.end();
}

pub fn panel_rect(st: &mut Stage, info: &ProgrammeInfo, bar: Rect, top: f32, w_max: f32) -> Rect {
    let w = bar.w.min(w_max);
    let inner = w - PAD * 2.0;
    let room = (bar.y - 24.0 - top).max(320.0);
    let scale = ui::theme().type_scale;
    let mut h = 24.0 + 48.0 + 48.0 + 26.0 + 36.0;
    if let Some(n) = &info.now
        && !n.description.is_empty()
    {
        let style = TextStyle::new(PANEL_LINE_PX, scale.regular, ui::paper(1.0))
            .width(inner)
            .lines(6);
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
