use glass_bench_render::{Painter, TextAlign, TextStyle};
use tv_core::epg::{Block, BlockKind, EpgChannel, EpgEvent, EpgModel};
use tv_core::geom::{Color, Rect};
use tv_core::media::SignalReading;

use crate::layout::Layout;
use crate::live::{duration_text, local_hm};
use crate::stage::Stage;
use crate::ui::{self, INK, paper, txt};

pub const GRID_ROW_H: f32 = 76.0;
pub const GRID_GAP: f32 = 6.0;
pub const LIST_ROW_H: f32 = 108.0;
pub const LIST_GAP: f32 = 8.0;
pub const PROG_ROW_H: f32 = 92.0;
pub const CHIP_H: f32 = 52.0;
pub const DETAIL_H: f32 = 214.0;
pub const CHANNEL_COL: f32 = 380.0;
pub const PX_PER_HOUR: f32 = 440.0;
const NOW_COLOR: u32 = 0xff6a5a;

#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub x: f32,
    pub w: f32,
    pub chips_y: f32,
    pub header_y: f32,
    pub area: Rect,
    pub detail: Option<Rect>,
    pub ch_w: f32,
    pub grid_x: f32,
    pub grid_w: f32,
    pub row_h: f32,
    pub gap: f32,
    pub visible: usize,
}

impl Geo {
    pub fn pitch(&self) -> f32 {
        self.row_h + self.gap
    }
}

pub fn geometry(lay: &Layout, grid: bool, row_h: f32, gap: f32) -> Geo {
    let dy = lay.vshift();
    let x = lay.col_x();
    let w = lay.col_w();
    let top = 176.0 + dy;
    let chips_y = top;
    let header_y = top + CHIP_H + 12.0;
    let (area_y, bottom, detail) = if grid {
        let detail = Rect::new(x, lay.h - 126.0 - DETAIL_H, w, DETAIL_H);
        (header_y + 42.0, detail.y - 16.0, Some(detail))
    } else {
        (header_y + 42.0, lay.h - 56.0, None)
    };
    let pitch = row_h + gap;
    let avail = (bottom - area_y).max(pitch);
    let visible = (((avail + gap) / pitch).floor() as usize).max(1);
    let area = Rect::new(x, area_y, w, visible as f32 * pitch - gap);
    let ch_w = if grid { CHANNEL_COL.min(w * 0.3) } else { 0.0 };
    let grid_x = x + ch_w + 16.0;
    Geo {
        x,
        w,
        chips_y,
        header_y,
        area,
        detail,
        ch_w,
        grid_x,
        grid_w: (x + w - grid_x).max(100.0),
        row_h,
        gap,
        visible,
    }
}

pub fn window_for(grid_w: f32) -> i64 {
    let hours = (grid_w / PX_PER_HOUR).max(1.0);
    let secs = (hours * 3600.0) as i64;
    (secs / tv_core::epg::STEP_SECS).max(2) * tv_core::epg::STEP_SECS
}

pub fn tile_color(name: &str) -> Color {
    let h = tv_providers_fnv(name);
    let hue = (h % 360) as f32;
    hsv(hue, 0.45, 0.62)
}

pub fn genre_hue(g: tv_core::epg::Group) -> f32 {
    use tv_core::epg::Group;
    match g {
        Group::Entertainment => 285.0,
        Group::Movies => 8.0,
        Group::Sport => 140.0,
        Group::News => 210.0,
        Group::Kids => 45.0,
        Group::Music => 325.0,
        _ => 0.0,
    }
}

pub fn channel_tile_color(c: &EpgChannel) -> Color {
    match c.genre_group() {
        Some(g) => hsv(genre_hue(g), 0.5, 0.6),
        None => tile_color(&c.name),
    }
}

pub fn logo_rect_grid(rect: Rect) -> Rect {
    Rect::new(rect.x + 78.0, rect.y + (rect.h - 54.0) * 0.5, 54.0, 54.0)
}

pub fn logo_rect_list(rect: Rect) -> Rect {
    Rect::new(rect.x + 100.0, rect.y + (rect.h - 64.0) * 0.5, 64.0, 64.0)
}

pub fn paint_logo(st: &mut Stage, p: &mut Painter, r: Rect, c: &EpgChannel) {
    let Some(url) = &c.logo else {
        return;
    };
    let src = crate::images::ImageSource::Url(url.clone());
    st.tex.want(src.clone(), LOGO_SIZE);
    if let Some(ready) = st.tex.get(&src, LOGO_SIZE) {
        p.fill(r, 14.0, Color::new(0.96, 0.96, 0.97, 1.0).alpha(ready.fade));
        let inner = Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h - 8.0);
        let uv = crate::ui::cover_uv(ready.size, 1.0, (0.5, 0.5));
        p.image(ready.tex, inner, 8.0, uv, Color::WHITE.alpha(ready.fade));
    }
}

pub const LOGO_SIZE: (u32, u32) = (96, 96);

fn tv_providers_fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h >> 8
}

fn hsv(h: f32, s: f32, v: f32) -> Color {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color::new(r + m, g + m, b + m, 1.0)
}

pub fn logo_tile(p: &mut Painter, r: Rect, c: &EpgChannel) {
    p.fill(r, 14.0, channel_tile_color(c));
    p.text(
        r.x,
        r.y + (r.h - 22.0 * 1.25) * 0.5,
        &c.initials(),
        TextStyle::new(22.0, 800, Color::WHITE)
            .width(r.w)
            .align(TextAlign::Center)
            .lines(1),
    );
}

pub fn lock_icon(p: &mut Painter, x: f32, y: f32, color: Color) {
    p.ring(Rect::new(x + 3.0, y, 12.0, 14.0), 6.0, 2.5, color);
    p.fill(Rect::new(x, y + 8.0, 18.0, 14.0), 3.0, color);
}

pub fn star_icon(p: &mut Painter, cx: f32, cy: f32, r: f32, color: Color) {
    let pts: Vec<(f32, f32)> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let rad = if i % 2 == 0 { r } else { r * 0.42 };
            (cx + rad * a.cos(), cy + rad * a.sin())
        })
        .collect();
    let step = 1.5;
    let mut y = cy - r;
    while y < cy + r * 0.82 {
        let mut xs: Vec<f32> = Vec::new();
        for i in 0..pts.len() {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % pts.len()];
            if (y0 <= y && y1 > y) || (y1 <= y && y0 > y) {
                xs.push(x0 + (y - y0) / (y1 - y0) * (x1 - x0));
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.as_chunks::<2>().0 {
            p.fill(Rect::new(pair[0], y, pair[1] - pair[0], step + 0.3), 0.0, color);
        }
        y += step;
    }
}

pub fn hd_badge(p: &mut Painter, x: f32, y: f32, color: Color) {
    p.ring(Rect::new(x, y, 38.0, 24.0), 7.0, 2.0, color);
    p.text(
        x,
        y + 2.0,
        "HD",
        TextStyle::new(16.0, 800, color)
            .width(38.0)
            .align(TextAlign::Center)
            .lines(1),
    );
}

pub fn progress_bar(p: &mut Painter, r: Rect, fraction: f32, fg: Color, bg: Color) {
    p.fill(r, r.h * 0.5, bg);
    let w = (r.w * fraction.clamp(0.0, 1.0)).max(if fraction > 0.0 { r.h } else { 0.0 });
    if w > 0.0 {
        p.fill(Rect::new(r.x, r.y, w.min(r.w), r.h), r.h * 0.5, fg);
    }
}

pub struct RowLook {
    pub focused: bool,
    pub focus_visible: bool,
    pub now: i64,
    pub pending: bool,
}

fn inside_rows(area: Rect, y: f32, h: f32) -> bool {
    y + h > area.y && y < area.bottom()
}

pub fn paint_channel_cell(p: &mut Painter, rect: Rect, area: Rect, c: &EpgChannel, look: &RowLook) {
    let on = look.focused && look.focus_visible;
    let lit = ui::keyboard_lit(on);
    let (ink, sub) = if lit {
        (INK, INK.alpha(0.65))
    } else {
        (txt(0.95), txt(0.6))
    };
    p.fill(rect, 18.0, paper(ui::pill_alpha(0.10, on)));
    let show = inside_rows(area, rect.y, rect.h);
    let tile = logo_rect_grid(rect);
    logo_tile(p, tile, c);
    if !show {
        return;
    }
    p.text(
        rect.x + 14.0,
        rect.y + (rect.h - 26.0 * 1.25) * 0.5,
        &c.number.to_string(),
        TextStyle::new(26.0, 700, sub).width(58.0).lines(1),
    );
    let tx = rect.x + 146.0;
    let badge_w = if c.encrypted || c.hd || c.favourite { 52.0 } else { 0.0 };
    let name_w = (rect.right() - 12.0 - badge_w - tx).max(20.0);
    p.text(
        tx,
        rect.y + 8.0,
        &c.name,
        TextStyle::new(26.0, 700, ink).width(name_w).lines(1),
    );
    let second = if c.radio {
        "Radio".to_string()
    } else {
        c.transponder.clone()
    };
    p.text(
        tx,
        rect.y + 42.0,
        &second,
        TextStyle::new(19.0, 400, sub).width(name_w).lines(1),
    );
    let bx = rect.right() - 12.0 - 40.0;
    if c.encrypted {
        lock_icon(p, bx + 10.0, rect.y + 8.0, sub);
    } else if c.hd {
        hd_badge(p, bx, rect.y + 8.0, sub);
    }
    if c.favourite {
        star_icon(p, bx + 19.0, rect.y + 54.0, 11.0, if lit { INK } else { Color::hex(0xf2c14e) });
    }
}

pub fn missing_guide_text(c: &EpgChannel, pending: bool) -> &'static str {
    if pending || !c.guide_loaded {
        crate::view_live::NO_GUIDE_YET
    } else {
        "No guide data"
    }
}

pub fn block_text(c: &EpgChannel, b: &Block, pending: bool) -> (String, String) {
    match b.kind {
        BlockKind::Event(i) => {
            let e = &c.events[i];
            (
                e.title.clone(),
                format!("{} to {}", local_hm(e.start), local_hm(e.end)),
            )
        }
        BlockKind::NoGuide => (missing_guide_text(c, pending).to_string(), String::new()),
    }
}

pub fn block_rect(m: &EpgModel, geo: &Geo, row_y: f32, b: &Block) -> Rect {
    let x0 = geo.grid_x + m.fraction(b.start) * geo.grid_w;
    let x1 = geo.grid_x + m.fraction(b.end) * geo.grid_w;
    Rect::new(x0 + 1.5, row_y, (x1 - x0 - 3.0).max(2.0), geo.row_h)
}

#[allow(clippy::too_many_arguments)]
pub fn paint_block(
    p: &mut Painter,
    rect: Rect,
    area: Rect,
    c: &EpgChannel,
    b: &Block,
    look: &RowLook,
    focused: bool,
) {
    let on = focused && look.focus_visible;
    let lit = ui::keyboard_lit(on);
    let none = b.kind == BlockKind::NoGuide;
    let rest = if none { 0.05 } else { 0.13 };
    p.fill(rect, 14.0, paper(ui::pill_alpha(rest, on)));
    if !on {
        p.ring(rect, 14.0, 1.0, paper(if focused { 0.55 } else { 0.1 }));
    }
    if let BlockKind::Event(i) = b.kind {
        let e: &EpgEvent = &c.events[i];
        if let Some(f) = e.progress_at(look.now) {
            let bar = Rect::new(rect.x + 14.0, rect.bottom() - 9.0, (rect.w - 28.0).max(0.0), 4.0);
            if bar.w > 6.0 {
                progress_bar(p, bar, f, if lit { INK.alpha(0.6) } else { paper(0.6) }, if lit { INK.alpha(0.15) } else { paper(0.15) });
            }
        }
    }
    if rect.w < 70.0 || !inside_rows(area, rect.y, rect.h) {
        return;
    }
    let (title, time) = block_text(c, b, look.pending);
    let (ink, sub) = if lit {
        (INK, INK.alpha(0.65))
    } else if none {
        (txt(0.45), txt(0.35))
    } else {
        (txt(0.95), txt(0.6))
    };
    let tw = rect.w - 28.0;
    p.text(
        rect.x + 14.0,
        rect.y + 8.0,
        &title,
        TextStyle::new(24.0, 700, ink).width(tw).lines(1),
    );
    if !time.is_empty() && rect.w >= 150.0 {
        p.text(
            rect.x + 14.0,
            rect.y + 40.0,
            &time,
            TextStyle::new(19.0, 400, sub).width(tw).lines(1),
        );
    }
}

pub fn paint_time_header(p: &mut Painter, m: &EpgModel, geo: &Geo) {
    let start = m.window_start();
    let mut t = start;
    while t < m.window_end() {
        let x = geo.grid_x + m.fraction(t) * geo.grid_w;
        if x + 110.0 <= geo.x + geo.w {
            p.text(
                x + 8.0,
                geo.header_y + 6.0,
                &local_hm(t),
                TextStyle::new(22.0, 600, txt(0.7)).width(96.0).lines(1),
            );
        }
        p.fill(
            Rect::new(x, geo.header_y + 4.0, 1.5, 30.0),
            0.0,
            paper(0.18),
        );
        t += tv_core::epg::STEP_SECS;
    }
}

pub fn paint_now_line(p: &mut Painter, m: &EpgModel, geo: &Geo, bottom: f32) {
    let Some(f) = m.now_fraction() else { return };
    let x = geo.grid_x + f * geo.grid_w;
    let c = Color::hex(NOW_COLOR);
    let bottom = bottom.min(geo.area.bottom());
    p.fill(
        Rect::new(x - 1.5, geo.header_y + 2.0, 3.0, (bottom - geo.header_y - 2.0).max(8.0)),
        1.5,
        c.alpha(0.9),
    );
    p.fill(Rect::new(x - 7.0, geo.header_y, 14.0, 8.0), 4.0, c);
}

pub struct DetailLook<'a> {
    pub channel: Option<&'a EpgChannel>,
    pub event: Option<&'a EpgEvent>,
    pub now: i64,
    pub signal: Option<SignalReading>,
    pub pending: bool,
}

pub fn paint_detail(_st: &mut Stage, p: &mut Painter, r: Rect, look: &DetailLook) {
    ui::glass(p, r, 36.0, 0.3);
    let pad = 32.0;
    let right_w = (r.w * 0.27).clamp(260.0, 420.0);
    let left_w = r.w - right_w - pad * 3.0;
    let lx = r.x + pad;
    let rx = r.right() - pad - right_w;
    let Some(c) = look.channel else {
        p.text(
            lx,
            r.y + 28.0,
            "No channel selected",
            TextStyle::new(30.0, 600, txt(0.6)).width(left_w).lines(1),
        );
        return;
    };
    match look.event {
        Some(e) => {
            p.text(
                lx,
                r.y + 20.0,
                &e.title,
                TextStyle::new(34.0, 700, txt(1.0)).width(left_w).lines(1),
            );
            let mut line = format!(
                "{} to {}, {}",
                local_hm(e.start),
                local_hm(e.end),
                duration_text(e.end - e.start)
            );
            if let Some(f) = e.progress_at(look.now) {
                line.push_str(&format!(", {}% through", (f * 100.0).round() as u32));
            }
            for extra in [e.genre.as_str(), e.rating.as_str()] {
                if !extra.is_empty() {
                    line.push_str(&format!(", {extra}"));
                }
            }
            p.text(
                lx,
                r.y + 66.0,
                &line,
                TextStyle::new(22.0, 500, txt(0.8)).width(left_w).lines(1),
            );
            if let Some(f) = e.progress_at(look.now) {
                progress_bar(
                    p,
                    Rect::new(lx, r.y + 106.0, left_w, 8.0),
                    f,
                    paper(0.85),
                    paper(0.18),
                );
            }
            let desc = if e.description.is_empty() {
                "No description in the guide".to_string()
            } else {
                e.description.clone()
            };
            p.text(
                lx,
                r.y + 126.0,
                &desc,
                TextStyle::new(21.0, 400, txt(0.75)).width(left_w).lines(3).leading(1.2),
            );
        }
        None => {
            let loaded = c.guide_loaded && !look.pending;
            p.text(
                lx,
                r.y + 20.0,
                missing_guide_text(c, look.pending),
                TextStyle::new(34.0, 700, txt(0.7)).width(left_w).lines(1),
            );
            if loaded {
                p.text(
                    lx,
                    r.y + 66.0,
                    "Nothing in the guide for this channel yet",
                    TextStyle::new(22.0, 400, txt(0.55)).width(left_w).lines(1),
                );
            }
        }
    }
    p.text(
        rx,
        r.y + 20.0,
        &format!("{}  {}", c.number, c.name),
        TextStyle::new(28.0, 700, txt(0.95)).width(right_w).lines(1),
    );
    let mut y = r.y + 62.0;
    if !c.transponder.is_empty() {
        p.text(
            rx,
            y,
            &c.transponder,
            TextStyle::new(21.0, 500, txt(0.7)).width(right_w).lines(1),
        );
        y += 34.0;
    }
    if c.encrypted {
        p.text(
            rx,
            y,
            "Encrypted",
            TextStyle::new(21.0, 500, txt(0.7)).width(right_w).lines(1),
        );
        y += 34.0;
    }
    if let Some(s) = look.signal {
        crate::panel::meter(p, rx, y - 2.0, s.quality, paper(0.9));
        p.text(
            rx + 70.0,
            y,
            &if s.locked {
                format!("Locked, quality {}%", s.quality)
            } else {
                "No lock".to_string()
            },
            TextStyle::new(21.0, 500, txt(0.8)).width(right_w - 70.0).lines(1),
        );
    }
}

pub fn paint_banner(
    st: &mut Stage,
    p: &mut Painter,
    lay: &Layout,
    e: &crate::data::LiveEntry,
    index: usize,
    now: i64,
    alpha: f32,
) {
    let (cur, next) = crate::live::now_next(&e.guide, now);
    let w = (lay.w - 192.0).clamp(300.0, 1400.0);
    let r = Rect::new(lay.w * 0.5 - w * 0.5, lay.h - 56.0 - 168.0, w, 168.0);
    p.push_alpha(alpha);
    ui::glass(p, r, 36.0, 0.45);
    let c = EpgChannel::new(
        e.item.id.clone(),
        crate::live::number_of(e, index).parse().unwrap_or(index as u32 + 1),
        &e.item.title,
    );
    logo_tile(p, Rect::new(r.x + 28.0, r.y + 28.0, 84.0, 84.0), &c);
    let tx = r.x + 136.0;
    let tw = r.w - 136.0 - 28.0;
    p.text(
        tx,
        r.y + 20.0,
        &format!("{}  {}", c.number, e.item.title),
        TextStyle::new(32.0, 700, txt(1.0)).width(tw).lines(1),
    );
    let now_line = match cur {
        Some(p) => format!("Now {}  {} to {}", p.title, local_hm(p.start_secs), local_hm(p.end_secs)),
        None => "No guide data".to_string(),
    };
    p.text(
        tx,
        r.y + 66.0,
        &now_line,
        TextStyle::new(24.0, 500, txt(0.85)).width(tw).lines(1),
    );
    if let Some(n) = next {
        p.text(
            tx,
            r.y + 100.0,
            &format!("Next {}  {}", local_hm(n.start_secs), n.title),
            TextStyle::new(22.0, 400, txt(0.65)).width(tw).lines(1),
        );
    }
    if let Some(c) = cur
        && c.end_secs > c.start_secs
    {
        let f = (now - c.start_secs) as f32 / (c.end_secs - c.start_secs) as f32;
        progress_bar(
            p,
            Rect::new(tx, r.bottom() - 28.0, tw, 8.0),
            f,
            paper(0.85),
            paper(0.2),
        );
    }
    let _ = st;
    p.pop_alpha();
}

pub struct ListRowLook<'a> {
    pub channel: &'a EpgChannel,
    pub now: i64,
    pub focused: bool,
    pub focus_visible: bool,
    pub pending: bool,
}

pub fn paint_list_row(p: &mut Painter, rect: Rect, area: Rect, look: &ListRowLook) {
    let c = look.channel;
    let on = look.focused && look.focus_visible;
    let lit = ui::keyboard_lit(on);
    let (ink, sub) = if lit {
        (INK, INK.alpha(0.7))
    } else if c.encrypted {
        (txt(0.5), txt(0.4))
    } else {
        (txt(0.95), txt(0.62))
    };
    p.fill(rect, 30.0, paper(ui::pill_alpha(0.08, on)));
    if look.focused && !on {
        p.ring(rect, 30.0, 1.5, paper(0.5));
    }
    let tile = logo_rect_list(rect);
    logo_tile(p, tile, c);
    if !inside_rows(area, rect.y, rect.h) {
        return;
    }
    p.text(
        rect.x + 20.0,
        rect.y + (rect.h - 30.0 * 1.25) * 0.5,
        &c.number.to_string(),
        TextStyle::new(30.0, 700, sub).width(72.0).lines(1),
    );
    let tx = rect.x + 184.0;
    let badge_w = 64.0;
    let tw = (rect.right() - 20.0 - badge_w - tx).max(40.0);
    p.text(
        tx,
        rect.y + 8.0,
        &c.name,
        TextStyle::new(30.0, 700, ink).width(tw).lines(1),
    );
    let (now, next) = c.now_next(look.now);
    let now_line = match now {
        Some(e) => format!("Now {}", e.title),
        None if c.encrypted => "Encrypted, needs a card or subscription".to_string(),
        None => missing_guide_text(c, look.pending).to_string(),
    };
    p.text(
        tx,
        rect.y + 46.0,
        &now_line,
        TextStyle::new(22.0, 500, sub).width(tw).lines(1),
    );
    if let Some(n) = next {
        p.text(
            tx,
            rect.y + 74.0,
            &format!("Next {} {}", local_hm(n.start), n.title),
            TextStyle::new(20.0, 400, sub).width(tw).lines(1),
        );
    }
    if let Some(f) = now.and_then(|e| e.progress_at(look.now)) {
        progress_bar(
            p,
            Rect::new(tx, rect.bottom() - 8.0, tw, 4.0),
            f,
            if lit { INK.alpha(0.6) } else { paper(0.6) },
            if lit { INK.alpha(0.15) } else { paper(0.15) },
        );
    }
    let bx = rect.right() - 20.0 - 40.0;
    if c.encrypted {
        lock_icon(p, bx + 10.0, rect.y + 14.0, sub);
    } else if c.hd {
        hd_badge(p, bx, rect.y + 14.0, sub);
    }
    if c.favourite {
        star_icon(p, bx + 19.0, rect.y + 70.0, 13.0, if lit { INK } else { Color::hex(0xf2c14e) });
    }
}

pub fn paint_programme_row(p: &mut Painter, rect: Rect, area: Rect, e: &EpgEvent, now: i64, focused: bool, focus_visible: bool) {
    let on = focused && focus_visible;
    let lit = ui::keyboard_lit(on);
    let (ink, sub) = if lit {
        (INK, INK.alpha(0.7))
    } else {
        (txt(0.95), txt(0.62))
    };
    p.fill(rect, 28.0, paper(ui::pill_alpha(0.08, on)));
    if focused && !on {
        p.ring(rect, 28.0, 1.5, paper(0.5));
    }
    if !inside_rows(area, rect.y, rect.h) {
        return;
    }
    let w = rect.w - 56.0;
    p.text(
        rect.x + 28.0,
        rect.y + 10.0,
        &e.title,
        TextStyle::new(28.0, 700, ink).width(w).lines(1),
    );
    let mut line = format!(
        "{} to {}, {}",
        local_hm(e.start),
        local_hm(e.end),
        duration_text(e.end - e.start)
    );
    if e.progress_at(now).is_some() {
        line.push_str(", on now");
    }
    if !e.genre.is_empty() {
        line.push_str(&format!(", {}", e.genre));
    }
    p.text(
        rect.x + 28.0,
        rect.y + 50.0,
        &line,
        TextStyle::new(21.0, 400, sub).width(w).lines(1),
    );
}
