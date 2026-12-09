use glass_bench_render::{Painter, TextStyle};
use tv_core::epg::EpgChannel;
use tv_core::geom::Rect;
use tv_core::media::SignalReading;

use crate::data::LiveEntry;
use crate::layout::Layout;
use crate::live::{local_hm, now_next};
use crate::live_paint::{logo_tile, progress_bar};
use crate::player::AudioReading;
use crate::ui::{INK, paper, txt};

pub const METER_BARS: usize = 24;

pub struct RadioLook<'a> {
    pub title: &'a str,
    pub entry: Option<&'a LiveEntry>,
    pub index: usize,
    pub now: i64,
    pub status: &'a str,
    pub reading: Option<AudioReading>,
    pub signal: Option<SignalReading>,
    pub phase_secs: f32,
}

pub fn bar_heights(reading: Option<AudioReading>, phase_secs: f32) -> [f32; METER_BARS] {
    let level = reading.map(|r| (r.rms * 4.0).clamp(0.0, 1.0)).unwrap_or(0.0);
    let mut out = [0.0; METER_BARS];
    for (i, h) in out.iter_mut().enumerate() {
        let wave = ((phase_secs * 5.0 + i as f32 * 0.7).sin() * 0.5 + 0.5) * 0.6 + 0.4;
        *h = (level * wave).clamp(0.04, 1.0);
    }
    out
}

pub fn paint(p: &mut Painter, lay: &Layout, look: &RadioLook) {
    p.fill(lay.full, 0.0, INK.alpha(0.97));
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
    let tile = Rect::new(x, top, tile_size, tile_size);
    logo_tile(p, tile, &channel);
    let tx = if wide { x + tile_size + 40.0 } else { x };
    let ty = if wide { top } else { top + tile_size + 24.0 };
    let tw = (x + w - tx).max(120.0);
    p.text(
        tx,
        ty,
        look.status,
        TextStyle::new(28.0, 500, txt(0.65)).width(tw).lines(1),
    );
    p.text(
        tx,
        ty + 40.0,
        look.title,
        TextStyle::new(if wide { 76.0 } else { 44.0 }, 700, txt(1.0))
            .width(tw)
            .lines(2)
            .leading(1.05),
    );
    let mut y = ty + if wide { 150.0 } else { 100.0 };
    if let Some(e) = look.entry {
        let (cur, next) = now_next(&e.guide, look.now);
        let now_line = match cur {
            Some(c) => format!(
                "Now {}  {} to {}",
                c.title,
                local_hm(c.start_secs),
                local_hm(c.end_secs)
            ),
            None => "No guide data".to_string(),
        };
        p.text(
            tx,
            y,
            &now_line,
            TextStyle::new(30.0, 500, txt(0.9)).width(tw).lines(2),
        );
        y += 44.0;
        if let Some(n) = next {
            p.text(
                tx,
                y,
                &format!("Next {}  {}", local_hm(n.start_secs), n.title),
                TextStyle::new(26.0, 400, txt(0.65)).width(tw).lines(1),
            );
            y += 40.0;
        }
        if let Some(c) = cur
            && c.end_secs > c.start_secs
        {
            let f = (look.now - c.start_secs) as f32 / (c.end_secs - c.start_secs) as f32;
            progress_bar(
                p,
                Rect::new(tx, y + 6.0, tw.min(700.0), 8.0),
                f,
                paper(0.85),
                paper(0.2),
            );
        }
    }
    let meter_y = (top + tile_size + 70.0).max(y + 40.0);
    let meter_h = if wide { 120.0 } else { 80.0 };
    let gap = 6.0;
    let bar_w = ((w - gap * (METER_BARS as f32 - 1.0)) / METER_BARS as f32).max(2.0);
    for (i, h) in bar_heights(look.reading, look.phase_secs).iter().enumerate() {
        let bh = meter_h * h;
        let bx = x + i as f32 * (bar_w + gap);
        p.fill(
            Rect::new(bx, meter_y + meter_h - bh, bar_w, bh),
            3.0,
            paper(0.8),
        );
    }
    if let Some(s) = look.signal {
        p.text(
            x,
            meter_y + meter_h + 24.0,
            &crate::live::reading_text(&s),
            TextStyle::new(24.0, 500, txt(0.6)).width(w).lines(1),
        );
    }
}
