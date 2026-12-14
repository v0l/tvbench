use glass_bench_render::{Painter, TextAlign, TextStyle};
use tv_core::focus::Key;
use tv_core::geom::{Color, Rect};
use tv_core::media::MediaId;

use crate::app::Env;
use crate::stage::Stage;
use crate::ui::{self, INK, paper, txt};
use glass_bench_core::router::Hits;

pub const ROW_H: f32 = 76.0;
pub const ROW_PITCH: f32 = 88.0;
const ERROR: u32 = 0xe0705a;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelRow {
    pub title: String,
    pub detail: String,
    pub value: String,
    pub dim: bool,
    pub meter: Option<u8>,
    pub bad: bool,
}

pub enum PanelOutcome {
    None,
    Close,
    Reload,
    Play(MediaId),
    Copy(String),
    OpenUrl(String),
}

pub trait Panel {
    fn press(&mut self, key: Key, env: &Env) -> PanelOutcome;
    fn step(&mut self, dt: f32, env: &Env);
    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env);
    fn hits(&self) -> &Hits;
    fn focus_at(&mut self, row: usize);
    fn rows(&self) -> Vec<PanelRow>;
    fn selected(&self) -> usize;
    fn keyboard(&self) -> Option<&tv_core::setup::Keyboard> {
        None
    }
    fn edit(&mut self, _e: tv_core::text_field::Edit) {}
    fn submit(&mut self) -> PanelOutcome {
        PanelOutcome::None
    }
    fn nav(&mut self, _n: tv_core::focus::Nav) {}
    fn focus_cell(&mut self, row: usize, _col: usize) {
        self.focus_at(row);
    }
    fn field(&self) -> Option<&tv_core::text_field::TextField> {
        self.keyboard().map(|k| &k.field)
    }
    fn busy(&self) -> bool {
        false
    }
    fn close_keyboard(&mut self) -> bool {
        false
    }
    fn back(&mut self) -> PanelOutcome {
        PanelOutcome::Close
    }
}

pub struct ListLook<'a> {
    pub title: &'a str,
    pub sub: &'a str,
    pub header_meter: Option<(u8, &'a str)>,
    pub rows: &'a [PanelRow],
    pub selected: usize,
}

pub fn paint_backdrop(p: &mut Painter, env: &Env) {
    let lay = env.layout;
    p.gradient(lay.full, 0.0, INK, Color::hex(0x161f33), 160.0);
    p.radial(
        Rect::new(-200.0, 200.0, 1500.0, 1100.0),
        0.0,
        Color::hex(0x3b4f8a).alpha(0.26),
        Color::hex(0x3b4f8a).alpha(0.0),
    );
    p.snapshot_backdrop();
}

pub fn meter(p: &mut Painter, x: f32, y: f32, percent: u8, color: Color) {
    let bars = crate::live::meter_bars(percent);
    for i in 0..4 {
        let h = 12.0 + i as f32 * 8.0;
        let c = if i < bars { color } else { color.alpha(0.2) };
        p.fill(Rect::new(x + i as f32 * 14.0, y + 36.0 - h, 9.0, h), 2.0, c);
    }
}

pub fn paint_plain_list(
    p: &mut Painter,
    hits: &mut Hits,
    env: &Env,
    title: &str,
    sub: &str,
    rows: &[PanelRow],
    selected: usize,
) -> usize {
    let look = ListLook {
        title,
        sub,
        header_meter: None,
        rows,
        selected,
    };
    paint_list(p, hits, env, &look)
}

pub fn paint_header(p: &mut Painter, env: &Env, title: &str, sub: &str, meter: Option<(u8, &str)>) {
    let lay = env.layout;
    let dy = lay.vshift();
    let x = lay.col_x();
    let w = lay.col_w().min(1500.0);
    p.text(
        x,
        130.0 + dy,
        title,
        TextStyle::new(52.0, 700, txt(1.0)).width(w).lines(1),
    );
    p.text(
        x,
        198.0 + dy,
        sub,
        TextStyle::new(28.0, 400, txt(0.7)).width(w).lines(1),
    );
    if let Some((percent, text)) = meter {
        let tw = 460.0_f32.min(w * 0.55);
        self::meter(p, x + w - tw - 70.0, 150.0 + dy, percent, paper(0.9));
        p.text(
            x + w - tw,
            150.0 + dy,
            text,
            TextStyle::new(24.0, 500, txt(0.8)).width(tw).lines(1),
        );
    }
}

pub fn paint_list(p: &mut Painter, hits: &mut Hits, env: &Env, look: &ListLook) -> usize {
    let lay = env.layout;
    let dy = lay.vshift();
    let x = lay.col_x();
    let w = lay.col_w().min(1500.0);
    hits.begin();
    paint_header(p, env, look.title, look.sub, look.header_meter);
    let top = 262.0 + dy;
    let room = lay.h - top - 70.0;
    let visible = ((room / ROW_PITCH).floor() as usize).clamp(2, 14);
    let shown = look.rows.len().min(visible);
    let anchor = lay.anchor_within(top + 12.0, shown.max(1) as f32 * ROW_PITCH);
    let spec = tv_core::scroll::ScrollSpec::new(look.rows.len() as f32, visible as f32, anchor);
    let target = tv_core::scroll::scroll_target(&spec, look.selected as f32, 1.0).round();
    let offset = hits.follow_rows(target, look.rows.len(), shown, env.settings.reduced);
    let first = (offset.round().max(0.0) as usize).min(look.rows.len().saturating_sub(shown));
    let panel = Rect::new(x, top, w, shown.max(1) as f32 * ROW_PITCH + 12.0);
    ui::glass(p, panel, 40.0, 0.25);
    p.push_clip(panel);
    for (n, row) in look.rows.iter().enumerate().skip(first).take(shown) {
        let y = panel.y + 12.0 + (n - first) as f32 * ROW_PITCH;
        let rect = Rect::new(panel.x + 12.0, y, panel.w - 24.0, ROW_H);
        hits.item(rect, Some(panel), n, 0);
        let sel = n == look.selected;
        ui::paint_row(p, rect, if sel { 1.0 } else { 0.0 });
        let ink = ui::row_ink(if sel { 1.0 } else { 0.0 });
        let (c, sub) = if sel {
            (ink, ink.alpha(0.7))
        } else if row.dim {
            (txt(0.45), txt(0.35))
        } else if row.bad {
            (Color::hex(ERROR), Color::hex(ERROR))
        } else {
            (txt(0.92), txt(0.6))
        };
        let value_w = if row.value.is_empty() {
            0.0
        } else {
            300.0_f32.min(w * 0.3)
        };
        let meter_w = if row.meter.is_some() { 80.0 } else { 0.0 };
        let text_w = rect.w - 72.0 - value_w - meter_w;
        let two = !row.detail.is_empty();
        let ty = if two {
            y + 3.0
        } else {
            y + (ROW_H - 30.0 * 1.25) * 0.5
        };
        p.text(
            rect.x + 36.0,
            ty,
            &row.title,
            TextStyle::new(30.0, 700, c).width(text_w).lines(1),
        );
        if two {
            p.text(
                rect.x + 36.0,
                y + 45.0,
                &row.detail,
                TextStyle::new(22.0, 400, sub).width(text_w).lines(1),
            );
        }
        if !row.value.is_empty() {
            p.text(
                rect.right() - 36.0 - meter_w - value_w,
                y + (ROW_H - 28.0 * 1.25) * 0.5,
                &row.value,
                TextStyle::new(28.0, 700, c)
                    .width(value_w)
                    .align(TextAlign::Right)
                    .lines(1),
            );
        }
        if let Some(m) = row.meter {
            meter(p, rect.right() - 36.0 - 56.0, y + 12.0, m, c);
        }
    }
    p.pop_clip();
    if look.rows.is_empty() {
        ui::message(p, x + 36.0, top + 24.0, "Nothing here yet.", "");
    }
    shown
}
