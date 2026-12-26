use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Mark, Query, Responses, Role, Space, Tree};
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};

use crate::live::{duration_text, local_hm};
use crate::live_paint::{channel_tile_color, missing_guide_text};
use crate::page_head::rgb;
use crate::pane::Pane;
use crate::ui;

const SCROLL: Id = Id::new("live-rows");
const ROW: Id = Id::new("live-row");
pub const TILE: Id = Id::new("live-tile");

pub fn phone_head(t: &mut Tree, index: usize, c: &EpgChannel, w: f32, h: f32) {
    t.row().w(w).h(h).gap(Space::None).align(Align::Center);
    t.spacer().flex(0.0).w(12.0);
    t.label(&c.number.to_string())
        .role(Role::Title)
        .text_size(18.0)
        .dim()
        .w(44.0)
        .wrap_lines(1);
    t.tile(&c.initials())
        .id(TILE.index(index as u32))
        .tint(rgb(channel_tile_color(c)))
        .scaled()
        .w(40.0)
        .h(40.0);
    t.spacer().flex(0.0).w(12.0);
    let name = t
        .label(&c.name)
        .role(Role::Title)
        .text_size(20.0)
        .w((w - 12.0 - 44.0 - 40.0 - 12.0 - 64.0).max(40.0))
        .wrap_lines(1);
    if c.encrypted {
        name.alpha(0.55);
    }
    t.spacer().flex(1.0);
    marks(t, c, h, 14.0);
    t.end();
}

#[derive(Default)]
pub struct LiveRows {
    cells: Pane,
    list: Pane,
    programmes: Pane,
}

#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub first: usize,
    pub end: usize,
    pub offset: f32,
    pub row_h: f32,
    pub gap: f32,
    pub focus: Option<usize>,
    pub current: Option<usize>,
    pub reduced: bool,
}

pub struct RowRect {
    pub index: usize,
    pub rect: Rect,
    pub tile: Option<Rect>,
}

impl Window {
    fn pitch(&self) -> f32 {
        self.row_h + self.gap
    }
}

fn open_rows(t: &mut Tree, area: Rect, win: &Window) {
    t.scroll(SCROLL)
        .w(area.w)
        .h(area.h)
        .scroll_offset(win.offset);
    t.col().w(area.w).gap(Space::None).align(Align::Start);
    t.spacer().flex(0.0).h(win.first as f32 * win.pitch());
}

fn close_rows(t: &mut Tree) {
    t.end();
    t.end();
}

fn open_row(t: &mut Tree, index: usize, win: &Window, w: f32) {
    let r = t
        .list_row(ROW.index(index as u32))
        .w(w)
        .h(win.row_h)
        .gap(Space::None)
        .pad_xy(Space::None, Space::None)
        .align(Align::Center);
    if win.focus != Some(index) {
        r.selected(win.current == Some(index)).passive();
    }
}

fn gap_after(t: &mut Tree, win: &Window) {
    t.spacer().flex(0.0).h(win.gap);
}

fn collect(pane: &Pane, area: Rect, win: &Window, tiles: bool) -> Vec<RowRect> {
    (win.first..win.end)
        .filter_map(|i| {
            let r = pane.ui.responses.get(ROW.index(i as u32)).rect;
            if r.w <= 0.0 {
                return None;
            }
            let tile = tiles.then(|| {
                let t = pane.ui.responses.get(TILE.index(i as u32)).rect;
                Rect::new(area.x + t.x, area.y + t.y, t.w, t.h)
            });
            Some(RowRect {
                index: i,
                rect: Rect::new(area.x + r.x, area.y + r.y, r.w, r.h),
                tile,
            })
        })
        .collect()
}

const NOWHERE: Id = Id::new("live-nowhere");

fn prepare(pane: &mut Pane, win: &Window) {
    pane.ui.set_pointer_override(Some(ui::pointer_mode()));
    match win.focus {
        Some(f) => pane.ui.set_focus(ROW.index(f as u32)),
        None => pane.ui.set_focus(NOWHERE),
    }
}

fn marks(t: &mut Tree, c: &EpgChannel, col_h: f32, top: f32) {
    t.col()
        .w(64.0)
        .h(col_h)
        .align(Align::Center)
        .gap(Space::None);
    t.spacer().flex(0.0).h(top);
    if c.encrypted {
        t.mark(Mark::Lock);
    } else if c.hd {
        t.mark(Mark::Hd);
    }
    if c.favourite {
        t.spacer().flex(0.0).h(6.0);
        t.mark(Mark::Star)
            .tint(rgb(crate::theme::Hue::Favourite.color()));
    }
    t.end();
}

impl LiveRows {
    pub fn step(&mut self, dt: f32) {
        self.cells.step(dt);
        self.list.step(dt);
        self.programmes.step(dt);
    }

    pub fn grid_cells(
        &mut self,
        p: &mut Painter,
        area: Rect,
        model: &EpgModel,
        win: &Window,
    ) -> Vec<RowRect> {
        prepare(&mut self.cells, win);
        let w = area.w;
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            open_rows(t, area, win);
            for i in win.first..win.end {
                let Some(c) = model.channel(i) else {
                    continue;
                };
                open_row(t, i, win, w);
                t.spacer().flex(0.0).w(14.0);
                t.label(&c.number.to_string())
                    .role(Role::Title)
                    .text_size(26.0)
                    .dim()
                    .w(64.0)
                    .wrap_lines(1);
                t.tile(&c.initials())
                    .id(TILE.index(i as u32))
                    .tint(rgb(channel_tile_color(c)))
                    .scaled()
                    .w(54.0)
                    .h(54.0);
                t.spacer().flex(0.0).w(14.0);
                let badge_w = if c.encrypted || c.hd || c.favourite {
                    52.0
                } else {
                    0.0
                };
                let name_w = (w - 146.0 - 12.0 - badge_w).max(20.0);
                t.col().w(name_w).align(Align::Start).gap(Space::None);
                t.label(&c.name)
                    .role(Role::Title)
                    .text_size(26.0)
                    .w(name_w)
                    .wrap_lines(1);
                let second = if c.radio {
                    "Radio"
                } else {
                    c.transponder.as_str()
                };
                t.label(second)
                    .role(Role::Hint)
                    .text_size(19.0)
                    .dim()
                    .w(name_w)
                    .wrap_lines(1);
                t.end();
                t.spacer().flex(1.0);
                marks(t, c, win.row_h, 8.0);
                t.spacer().flex(0.0).w(12.0);
                t.end();
                gap_after(t, win);
            }
            close_rows(t);
        };
        self.cells.run(p, area, win.reduced, &mut build);
        collect(&self.cells, area, win, true)
    }

    pub fn list_rows(
        &mut self,
        p: &mut Painter,
        area: Rect,
        model: &EpgModel,
        now: i64,
        pending: bool,
        win: &Window,
    ) -> Vec<RowRect> {
        prepare(&mut self.list, win);
        let w = area.w;
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            open_rows(t, area, win);
            for i in win.first..win.end {
                let Some(c) = model.channel(i) else {
                    continue;
                };
                open_row(t, i, win, w);
                t.spacer().flex(0.0).w(20.0);
                t.label(&c.number.to_string())
                    .role(Role::Title)
                    .text_size(30.0)
                    .dim()
                    .w(80.0)
                    .wrap_lines(1);
                t.tile(&c.initials())
                    .id(TILE.index(i as u32))
                    .tint(rgb(channel_tile_color(c)))
                    .scaled()
                    .w(64.0)
                    .h(64.0);
                t.spacer().flex(0.0).w(20.0);
                let tw = (w - 100.0 - 64.0 - 20.0 - 20.0 - 64.0).max(40.0);
                let (now_ev, next) = c.now_next(now);
                let now_line = match now_ev {
                    Some(e) => format!("Now {}", e.title),
                    None if c.encrypted => "Encrypted, needs a card or subscription".to_string(),
                    None => missing_guide_text(c, pending).to_string(),
                };
                t.col().w(tw).align(Align::Start).gap(Space::None);
                let name = t
                    .label(&c.name)
                    .role(Role::Title)
                    .text_size(30.0)
                    .w(tw)
                    .wrap_lines(1);
                if c.encrypted {
                    name.alpha(0.55);
                }
                t.label(&now_line)
                    .role(Role::Hint)
                    .text_size(22.0)
                    .dim()
                    .w(tw)
                    .wrap_lines(1);
                if let Some(n) = next {
                    t.label(&format!("Next {} {}", local_hm(n.start), n.title))
                        .role(Role::Hint)
                        .text_size(20.0)
                        .dim()
                        .w(tw)
                        .wrap_lines(1);
                }
                if let Some(f) = now_ev.and_then(|e| e.progress_at(now)) {
                    t.progress(f).w(tw).h(4.0);
                }
                t.end();
                t.spacer().flex(1.0);
                marks(t, c, win.row_h, 14.0);
                t.spacer().flex(0.0).w(20.0);
                t.end();
                gap_after(t, win);
            }
            close_rows(t);
        };
        self.list.run(p, area, win.reduced, &mut build);
        collect(&self.list, area, win, true)
    }

    pub fn programme_rows(
        &mut self,
        p: &mut Painter,
        area: Rect,
        events: &[EpgEvent],
        now: i64,
        win: &Window,
    ) -> Vec<RowRect> {
        prepare(&mut self.programmes, win);
        let w = area.w;
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            open_rows(t, area, win);
            for i in win.first..win.end {
                let Some(e) = events.get(i) else {
                    continue;
                };
                open_row(t, i, win, w);
                t.spacer().flex(0.0).w(28.0);
                let tw = w - 56.0;
                t.col().w(tw).align(Align::Start).gap(Space::None);
                t.label(&e.title)
                    .role(Role::Title)
                    .text_size(28.0)
                    .w(tw)
                    .wrap_lines(1);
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
                t.label(&line)
                    .role(Role::Hint)
                    .text_size(21.0)
                    .dim()
                    .w(tw)
                    .wrap_lines(1);
                t.end();
                t.end();
                gap_after(t, win);
            }
            close_rows(t);
        };
        self.programmes.run(p, area, win.reduced, &mut build);
        collect(&self.programmes, area, win, false)
    }
}
