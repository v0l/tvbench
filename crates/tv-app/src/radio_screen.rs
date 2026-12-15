use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Query, Responses, Role, Space, Tree};
use tv_core::epg::EpgChannel;
use tv_core::geom::Rect;
use tv_core::media::SignalReading;

use crate::data::LiveEntry;
use crate::layout::Layout;
use crate::live_paint::channel_tile_color;
use crate::page_head::rgb;
use crate::pane::Pane;
use crate::player::AudioReading;
use crate::ui::{ink, paper};

pub const METER_BARS: usize = 24;

pub struct RadioLook<'a> {
    pub title: &'a str,
    pub entry: Option<&'a LiveEntry>,
    pub index: usize,
    pub now: i64,
    pub info: Option<&'a crate::live::ProgrammeInfo>,
    pub status: &'a str,
    pub reading: Option<AudioReading>,
    pub signal: Option<SignalReading>,
    pub phase_secs: f32,
}

pub fn bar_heights(reading: Option<AudioReading>, phase_secs: f32) -> [f32; METER_BARS] {
    let level = reading
        .map(|r| (r.rms * 4.0).clamp(0.0, 1.0))
        .unwrap_or(0.0);
    let mut out = [0.0; METER_BARS];
    for (i, h) in out.iter_mut().enumerate() {
        let wave = ((phase_secs * 5.0 + i as f32 * 0.7).sin() * 0.5 + 0.5) * 0.6 + 0.4;
        *h = (level * wave).clamp(0.04, 1.0);
    }
    out
}

#[derive(Default)]
pub struct RadioScreen {
    head: Pane,
    foot: Pane,
}

impl RadioScreen {
    pub fn step(&mut self, dt: f32) {
        self.head.step(dt);
        self.foot.step(dt);
    }

    pub fn show(
        &mut self,
        card: &mut crate::programme_card::ProgrammeCard,
        p: &mut Painter,
        lay: &Layout,
        look: &RadioLook,
    ) {
        p.fill(lay.full, 0.0, ink().alpha(0.97));
        let wide = lay.w >= 900.0;
        let x = lay.col_x() + if wide { 64.0 } else { 24.0 };
        let w = lay.col_w() - if wide { 128.0 } else { 48.0 };
        let tile_size = if wide { 260.0 } else { 160.0 };
        let top = (lay.h * 0.5 - tile_size - 60.0).max(lay.full.y + 48.0);
        let number = look
            .entry
            .map(|e| {
                crate::live::number_of(e, look.index)
                    .parse()
                    .unwrap_or(look.index as u32 + 1)
            })
            .unwrap_or(0);
        let id = look
            .entry
            .map(|e| e.item.id.clone())
            .unwrap_or_else(|| tv_core::media::MediaId::new("radio", look.title));
        let channel = EpgChannel::new(id, number, look.title);
        let tx = if wide { x + tile_size + 40.0 } else { x };
        let ty = if wide { top } else { top + tile_size + 24.0 };
        let tw = (x + w - tx).max(120.0);
        let head_h = if wide { 150.0 } else { 100.0 };
        let head_area = Rect::new(x, top, w, (ty - top) + head_h);
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().w(w).align(Align::Start).gap(Space::Sm);
            if wide {
                t.row().w(w).h(tile_size).align(Align::Start).gap(Space::Lg);
            }
            t.tile(&channel.initials())
                .tint(rgb(channel_tile_color(&channel)))
                .scaled()
                .w(tile_size)
                .h(tile_size);
            if wide {
                t.col().w(tw).align(Align::Start).gap(Space::Sm);
            }
            t.label(look.status)
                .role(Role::Body)
                .dim()
                .w(tw)
                .wrap_lines(1);
            t.label(look.title)
                .role(Role::Display)
                .text_size(if wide { 76.0 } else { 44.0 })
                .w(tw)
                .wrap_lines(2);
            if wide {
                t.end();
                t.end();
            }
            t.end();
        };
        self.head.run(p, head_area, false, &mut build);
        let mut y = ty + head_h;
        if let Some(info) = look.info {
            y = card.lines(p, (tx, y), tw, info, wide);
        }
        let meter_y = (top + tile_size + 70.0).max(y + 40.0);
        let meter_h = if wide { 120.0 } else { 80.0 };
        let gap = 6.0;
        let bar_w = ((w - gap * (METER_BARS as f32 - 1.0)) / METER_BARS as f32).max(2.0);
        for (i, h) in bar_heights(look.reading, look.phase_secs)
            .iter()
            .enumerate()
        {
            let bh = meter_h * h;
            let bx = x + i as f32 * (bar_w + gap);
            p.fill(
                Rect::new(bx, meter_y + meter_h - bh, bar_w, bh),
                3.0,
                paper(0.8),
            );
        }
        if let Some(s) = look.signal {
            let text = crate::live::reading_text(&s);
            let area = Rect::new(x, meter_y + meter_h + 24.0, w, 40.0);
            let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
                t.label(&text).role(Role::Hint).dim().w(w).wrap_lines(1);
            };
            self.foot.run(p, area, false, &mut build);
        }
    }
}
