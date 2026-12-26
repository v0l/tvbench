use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, SurfaceStyle, Tree};
use tv_core::epg::{EpgChannel, EpgEvent};
use tv_core::media::SignalReading;
use tv_core::metadata::programme::ProgrammeInfo;

use crate::live::{duration_text, local_hm};
use crate::live_paint::{DetailLook, missing_guide_text};
use crate::pane::Pane;
use crate::ui;

const PLAY: Id = Id::new("live-panel-play");
const PAD: f32 = 32.0;
const POSTER_W: f32 = 96.0;
const DESC_LINE: f32 = 27.0;
const NARROW: f32 = 380.0;
const FULL_H: f32 = 360.0;

#[derive(Default)]
pub struct LiveCards {
    detail: Pane,
    panel: Pane,
    status: Pane,
    phone: Pane,
}

pub struct PanelSpec<'a> {
    pub rect: Rect,
    pub channel: &'a EpgChannel,
    pub event: &'a EpgEvent,
    pub info: Option<&'a ProgrammeInfo>,
    pub focus_visible: bool,
    pub reduced: bool,
}

pub struct PhoneCard<'a> {
    pub channel: &'a EpgChannel,
    pub event: Option<&'a EpgEvent>,
    pub now: i64,
    pub pending: bool,
    pub empty: Option<&'a (String, String)>,
}

pub struct PanelOut {
    pub play: Rect,
    pub poster: Option<Rect>,
}

fn glass(dark: f32) -> SurfaceStyle {
    SurfaceStyle::new(glass_stack(&ui::theme(), dark))
}

fn row(t: &mut Tree, h: f32, w: f32) {
    t.row().w(w).h(h).align(Align::Start).gap(Space::None);
}

fn line_text(t: &mut Tree, text: &str, px: f32, w: f32, dim: bool, lines: usize) {
    let l = t
        .label(text)
        .role(Role::Hint)
        .text_size(px)
        .w(w)
        .wrap_lines(lines);
    if dim {
        l.dim();
    }
}

fn event_line(e: &EpgEvent, now: i64) -> String {
    let mut line = format!(
        "{} to {}, {}",
        local_hm(e.start),
        local_hm(e.end),
        duration_text(e.end - e.start)
    );
    if let Some(f) = e.progress_at(now) {
        line.push_str(&format!(", {}% through", (f * 100.0).round() as u32));
    }
    for extra in [e.genre.as_str(), e.rating.as_str()] {
        if !extra.is_empty() {
            line.push_str(&format!(", {extra}"));
        }
    }
    line
}

fn signal_line(s: &SignalReading) -> String {
    if s.locked {
        format!("Locked, quality {}%", s.quality)
    } else {
        "No lock".to_string()
    }
}

impl LiveCards {
    pub fn step(&mut self, dt: f32) {
        self.detail.step(dt);
        self.panel.step(dt);
        self.status.step(dt);
        self.phone.step(dt);
    }

    pub fn status(&mut self, p: &mut Painter, at: Rect, text: &str) {
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().w(at.w).align(Align::Start);
            line_text(t, text, 22.0, at.w, true, 1);
            t.end();
        };
        self.status.run(p, at, false, &mut build);
    }

    pub fn phone_card(&mut self, p: &mut Painter, r: Rect, s: &PhoneCard) {
        let (c, event, now) = (s.channel, s.event, s.now);
        let (pending, empty) = (s.pending, s.empty);
        let w = r.w;
        let tw = w.max(64.0);
        let (on_now, next) = c.now_next(now);
        let now_ev = event.or(on_now);
        let next = next.filter(|_| now_ev.map(|e| e.start) == on_now.map(|e| e.start));
        let head = format!("{}  {}", c.number, c.name);
        let empty = empty.filter(|(title, _)| !title.is_empty());
        let title = now_ev
            .map(|e| e.title.clone())
            .or_else(|| empty.map(|e| e.0.clone()))
            .unwrap_or_else(|| missing_guide_text(c, pending).to_string());
        let time = now_ev.map(|e| event_line(e, now)).unwrap_or_default();
        let progress = now_ev.and_then(|e| e.progress_at(now));
        let desc = now_ev
            .map(|e| e.description.clone())
            .filter(|d| !d.is_empty());
        let next_line = next
            .map(|n| format!("Next {} {}", local_hm(n.start), n.title))
            .or_else(|| empty.map(|e| e.1.clone()));
        let encrypted = c.encrypted;
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().w(w).align(Align::Start).gap(Space::None);
            t.label(&head)
                .role(Role::Hint)
                .text_size(18.0)
                .w(tw)
                .wrap_lines(1);
            t.label(&title)
                .role(Role::Title)
                .text_size(26.0)
                .w(tw)
                .wrap_lines(1);
            if !time.is_empty() {
                line_text(t, &time, 16.0, tw, true, 1);
            }
            if let Some(f) = progress {
                t.progress(f).w(tw).h(6.0);
            }
            if let Some(d) = &desc {
                line_text(t, d, 16.0, tw, true, 1);
            } else if let Some(n) = &next_line {
                line_text(t, n, 18.0, tw, true, 1);
            }
            if encrypted {
                line_text(t, "Encrypted", 16.0, tw, true, 1);
            }
            t.end();
        };
        self.phone.run(p, r, false, &mut build);
    }

    pub fn detail(&mut self, p: &mut Painter, r: Rect, look: &DetailLook) {
        let right_w = (r.w * 0.27).clamp(260.0, 420.0);
        let left_w = r.w - right_w - PAD * 3.0;
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass(0.3))
                .w(r.w)
                .h(r.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Start);
            let Some(c) = look.channel else {
                t.spacer().flex(0.0).h(28.0);
                row(t, 44.0, r.w);
                t.spacer().flex(0.0).w(PAD);
                t.label("No channel selected")
                    .role(Role::Title)
                    .text_size(30.0)
                    .dim()
                    .w(left_w)
                    .wrap_lines(1);
                t.end();
                t.end();
                return;
            };
            t.spacer().flex(0.0).h(20.0);
            row(t, r.h - 20.0, r.w);
            t.spacer().flex(0.0).w(PAD);
            t.col().w(left_w).align(Align::Start).gap(Space::None);
            match look.event {
                Some(e) => {
                    row(t, 46.0, left_w);
                    t.label(&e.title).role(Role::Title).w(left_w).wrap_lines(1);
                    t.end();
                    row(t, 40.0, left_w);
                    line_text(t, &event_line(e, look.now), 22.0, left_w, false, 1);
                    t.end();
                    row(t, 20.0, left_w);
                    if let Some(f) = e.progress_at(look.now) {
                        t.progress(f).w(left_w).h(8.0);
                    }
                    t.end();
                    let desc = if e.description.is_empty() {
                        "No description in the guide"
                    } else {
                        e.description.as_str()
                    };
                    line_text(t, desc, 21.0, left_w, true, 3);
                }
                None => {
                    row(t, 46.0, left_w);
                    t.label(missing_guide_text(c, look.pending))
                        .role(Role::Title)
                        .dim()
                        .w(left_w)
                        .wrap_lines(1);
                    t.end();
                    if c.guide_loaded && !look.pending {
                        line_text(
                            t,
                            "Nothing in the guide for this channel yet",
                            22.0,
                            left_w,
                            true,
                            1,
                        );
                    }
                }
            }
            t.end();
            t.spacer().flex(1.0);
            t.col().w(right_w).align(Align::Start).gap(Space::None);
            row(t, 42.0, right_w);
            t.label(&format!("{}  {}", c.number, c.name))
                .role(Role::Title)
                .text_size(28.0)
                .w(right_w)
                .wrap_lines(1);
            t.end();
            if !c.transponder.is_empty() {
                row(t, 34.0, right_w);
                line_text(t, &c.transponder, 21.0, right_w, true, 1);
                t.end();
            }
            if c.encrypted {
                row(t, 34.0, right_w);
                line_text(t, "Encrypted", 21.0, right_w, true, 1);
                t.end();
            }
            if let Some(s) = look.signal {
                row(t, 40.0, right_w);
                t.meter(f32::from(s.quality) / 100.0).w(56.0).h(36.0);
                t.spacer().flex(0.0).w(14.0);
                line_text(t, &signal_line(&s), 21.0, right_w - 70.0, false, 1);
                t.end();
            }
            t.end();
            t.spacer().flex(0.0).w(PAD);
            t.end();
            t.end();
        };
        self.detail.run(p, r, false, &mut build);
    }

    pub fn panel(&mut self, p: &mut Painter, s: &PanelSpec) -> PanelOut {
        let r = s.rect;
        let (c, e) = (s.channel, s.event);
        let has_poster = s.info.is_some_and(|i| i.poster_url.is_some());
        let tw_full = r.w - PAD * 2.0;
        let tw = if has_poster {
            tw_full - POSTER_W - 20.0
        } else {
            tw_full
        };
        let head = format!(
            "{} {}, {} to {}, {}",
            c.number,
            c.name,
            local_hm(e.start),
            local_hm(e.end),
            duration_text(e.end - e.start)
        );
        let tags: Vec<&str> = [e.genre.as_str(), e.rating.as_str()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect();
        let desc = if e.description.is_empty() {
            "No description in the guide"
        } else {
            e.description.as_str()
        };
        let cast = s.info.filter(|i| !i.cast.is_empty()).map(|i| {
            let names: Vec<&str> = i.cast.iter().take(4).map(String::as_str).collect();
            format!("With {}", names.join(", "))
        });
        let head_lines = if tw < NARROW { 2 } else { 1 };
        let head_h = if tw < NARROW { 64.0 } else { 40.0 };
        let play_w = (tw_full < NARROW).then_some(tw_full);
        let tight = r.h < FULL_H;
        let (title_h, title_lines) = if tight { (44.0, 1) } else { (78.0, 2) };
        let fixed = 22.0
            + title_h
            + head_h
            + if tags.is_empty() { 0.0 } else { 34.0 }
            + if cast.is_some() { 34.0 } else { 0.0 }
            + 56.0
            + PAD;
        let desc_lines = if tight {
            (((r.h - fixed) / DESC_LINE).max(0.0) as usize).min(3)
        } else {
            3
        };
        let desc_h = if tight {
            desc_lines as f32 * DESC_LINE
        } else {
            82.0
        };
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass(0.8))
                .w(r.w)
                .h(r.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Start);
            t.spacer().flex(0.0).h(22.0);
            row(t, title_h, r.w);
            t.spacer().flex(0.0).w(PAD);
            t.label(&e.title)
                .role(Role::Title)
                .w(tw)
                .wrap_lines(title_lines);
            t.end();
            row(t, head_h, r.w);
            t.spacer().flex(0.0).w(PAD);
            line_text(t, &head, 22.0, tw, false, head_lines);
            t.end();
            if !tags.is_empty() {
                row(t, 34.0, r.w);
                t.spacer().flex(0.0).w(PAD);
                t.label(&tags.join("   "))
                    .role(Role::Hint)
                    .text_size(20.0)
                    .w(tw)
                    .wrap_lines(1);
                t.end();
            }
            if desc_lines > 0 {
                row(t, desc_h, r.w);
                t.spacer().flex(0.0).w(PAD);
                line_text(t, desc, 21.0, tw, true, desc_lines);
                t.end();
            }
            if let Some(cast) = &cast {
                row(t, 34.0, r.w);
                t.spacer().flex(0.0).w(PAD);
                line_text(t, cast, 20.0, tw_full, true, 1);
                t.end();
            }
            t.spacer().flex(1.0);
            row(t, 56.0, r.w);
            t.spacer().flex(0.0).w(PAD);
            let play = t.button(PLAY, "Play channel now").h(56.0);
            if let Some(w) = play_w {
                play.w(w);
            }
            t.end();
            t.spacer().flex(0.0).h(PAD);
            t.end();
        };
        if s.focus_visible {
            self.panel.ui.set_focus(PLAY);
        }
        self.panel.run(p, r, s.reduced, &mut build);
        let b = self.panel.ui.responses.get(PLAY).rect;
        PanelOut {
            play: Rect::new(r.x + b.x, r.y + b.y, b.w, b.h),
            poster: has_poster.then(|| {
                Rect::new(
                    r.right() - PAD - POSTER_W,
                    r.y + 22.0,
                    POSTER_W,
                    POSTER_W * 1.5,
                )
            }),
        }
    }
}
