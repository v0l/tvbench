use glass_bench_core::geom::{Color, Rect};
use glass_bench_render::Painter;
use tv_core::epg::{Block, BlockKind, EpgChannel, EpgEvent, EpgModel};
use tv_core::media::SignalReading;

use crate::layout::Layout;
use crate::live::local_hm;
use crate::stage::Stage;

pub const GRID_ROW_H: f32 = 76.0;
pub const GRID_GAP: f32 = 6.0;
pub const LIST_ROW_H: f32 = 108.0;
pub const LIST_GAP: f32 = 8.0;
pub const PROG_ROW_H: f32 = 92.0;
pub const CHIP_H: f32 = 52.0;
pub const DETAIL_H: f32 = 214.0;
pub const CHANNEL_COL: f32 = 380.0;
pub const PX_PER_HOUR: f32 = 440.0;
use crate::theme::Hue;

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

pub fn show_logo(st: &mut Stage, p: &mut Painter, r: Rect, c: &EpgChannel) {
    let Some(url) = &c.logo else {
        return;
    };
    let src = crate::images::ImageSource::Url(url.clone());
    st.tex.want(src.clone(), LOGO_SIZE);
    if let Some(ready) = st.tex.get(&src, LOGO_SIZE) {
        glass_bench_ui::channel_logo(
            p,
            r,
            &glass_bench_ui::ChannelLogo {
                tex: ready.tex,
                size: ready.size,
                fade: ready.fade,
                plate: Hue::LogoPlate.color(),
            },
            Hue::Image.color(),
        );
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

pub struct DetailLook<'a> {
    pub channel: Option<&'a EpgChannel>,
    pub event: Option<&'a EpgEvent>,
    pub now: i64,
    pub signal: Option<SignalReading>,
    pub pending: bool,
}
