use glass_bench_core::focus::{Jump, Nav};
use glass_bench_core::geom::Rect;
use glass_bench_core::input::Point;
use glass_bench_core::scroll::{FocusVia, Scroller};
use glass_bench_render::Painter;
use glass_bench_ui::{
    Overflow, Segment, SegmentedConfig, SegmentedState, layout_segments, measure_segments,
    segmented_control,
};
use glass_bench_widgets::{Align, Id, Query, Responses, Space, Tree};
use tv_core::epg::{EpgEvent, EpgModel};

use super::*;
use crate::layout::PhoneScreen;
use crate::phone_page::{self, PAD, PhoneCell, PhonePage, TOUCH, card_skin};
use crate::stage::Stage;

pub const ROW_H: f32 = 96.0;
pub const ROW_GAP: f32 = 8.0;
pub const GUIDE_ROW_H: f32 = 72.0;
pub const GUIDE_GAP: f32 = 8.0;
pub const CHIP_H: f32 = 52.0;
pub const CARD_H: f32 = 156.0;
pub const NOW_W: f32 = 76.0;
pub const PX_PER_MIN: f32 = 36.0;
const CHIP_TEXT: f32 = 17.0;
const BACK_W: f32 = 56.0;
const CHIP_PAD: f32 = 0.12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Chip(usize),
    Channel(usize),
    Back,
    Block(usize, usize),
}

impl PhoneCell for Cell {
    fn id(self) -> Id {
        match self {
            Cell::Chip(i) => Id::new("phone-live-chip").index(i as u32),
            Cell::Channel(i) => Id::new("phone-live-channel").index(i as u32),
            Cell::Back => Id::new("phone-live-back"),
            Cell::Block(r, c) => Id::new("phone-live-block")
                .index(r as u32)
                .index(c as u32),
        }
    }
}

pub struct PhoneLive {
    pub page: PhonePage<Cell>,
    x: Scroller,
    x_fit: bool,
    inside: Option<usize>,
    chips: SegmentedState,
    chip_draws: Vec<(usize, Rect, bool)>,
    chip_row: Rect,
    guide_area: Rect,
    card_area: Rect,
    chip_layout: Option<glass_bench_ui::SegmentedLayout>,
}

impl crate::phone_page::HasScreen for PhoneLive {
    fn screen_mut(&mut self) -> &mut PhoneScreen {
        &mut self.page.screen
    }
}

impl PhoneLive {
    pub fn new(screen: PhoneScreen) -> PhoneLive {
        let theme = ui::skin().theme;
        PhoneLive {
            page: PhonePage::new(screen),
            x: Scroller::new(glass_bench_core::scroll::ScrollConfig {
                fling_min: CHIP_PAD,
                ..Default::default()
            }),
            x_fit: false,
            inside: None,
            chips: SegmentedState::new(&theme, 1, 0),
            chip_draws: Vec::new(),
            chip_row: Rect::default(),
            guide_area: Rect::default(),
            card_area: Rect::default(),
            chip_layout: None,
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.page.step(dt);
        self.x.step(dt);
        self.chips.step(dt);
    }

    pub fn guide_row(&self) -> Option<usize> {
        self.inside
    }

    pub fn focused_block(&self) -> Option<usize> {
        match self.page.focused() {
            Some(Cell::Block(_, b)) => Some(b),
            _ => None,
        }
    }

    pub fn x_offset(&self) -> f32 {
        self.x.offset()
    }

    pub fn x_max(&self) -> f32 {
        self.x.max()
    }

    pub fn guide_area(&self) -> Rect {
        self.guide_area
    }

    pub fn card_area(&self) -> Rect {
        self.card_area
    }

    pub fn chip_draws(&self) -> &[(usize, Rect, bool)] {
        &self.chip_draws
    }

    pub fn targets(&self) -> &[(Cell, Rect)] {
        self.page.targets()
    }

    pub fn design_targets(&self, design_scale: f32) -> Vec<(Cell, Rect)> {
        self.targets()
            .iter()
            .map(|(c, _)| (*c, self.page.design_rect(*c, design_scale)))
            .collect()
    }

    pub fn open_row(&mut self, row: usize) {
        self.inside = Some(row);
        self.x_fit = false;
        self.x.scroll_to(0.0);
        self.page.to_top();
    }

    pub fn close_row(&mut self) {
        self.inside = None;
        self.page.to_top();
    }

    fn span(&self, window: i64) -> f32 {
        let view = self.guide_area.w.max(TOUCH);
        let pps = PX_PER_MIN / 60.0;
        self.page.inner_w() + (window as f32 * pps).max(view)
    }

    fn scroll_guide(&mut self, dx: f32, window: i64, touch: bool) -> bool {
        if self.inside.is_none() {
            return false;
        }
        let view = self.guide_area.w.max(TOUCH);
        self.x.set_extent(self.span(window), view);
        crate::page::scroll_by(&mut self.x, dx, touch)
    }
}

pub(super) fn guide_events(model: &EpgModel, row: usize, now: i64) -> Vec<EpgEvent> {
    model
        .channel(row)
        .map(|c| {
            c.events
                .iter()
                .filter(|e| e.end > now)
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

impl LiveView {
    pub fn phone_on(&self) -> bool {
        self.phone.is_some()
    }

    fn phone_cells(&mut self, chips: usize) {
        let now = self.now;
        let Some(p) = self.phone.as_ref() else {
            return;
        };
        let inside = p.inside;
        let mut cells: Vec<Vec<Cell>> = vec![(0..chips).map(Cell::Chip).collect()];
        let start = match inside {
            Some(row) => {
                let events = guide_events(&self.model, row, now);
                let mut line: Vec<Cell> = vec![Cell::Back];
                line.extend((0..events.len()).map(|b| Cell::Block(row, b)));
                cells.push(line);
                (1, 0)
            }
            None => {
                for i in 0..self.model.count() {
                    cells.push(vec![Cell::Channel(i)]);
                }
                (self.model.focus_row() + 1, 0)
            }
        };
        if let Some(p) = self.phone.as_mut() {
            p.page.sync(cells, start);
        }
    }

    pub fn paint_phone(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        self.stacked = true;
        self.anchor = lay.anchor_within(0.0, lay.h);
        let sk = ui::skin();
        crate::panel::show_backdrop(p, env);
        self.hits.begin();
        let chips = self.chip_count();
        let labels: Vec<String> = (0..chips).map(|i| self.chip_label(i)).collect();
        self.phone_cells(chips);
        self.layout_phone(env, st, &labels);
        self.draw_phone_chips(st, p, &sk, &labels);
        self.show_phone_status(st, p);
        let (area, card, inside) = match self.phone.as_ref() {
            Some(p) => (p.guide_area, p.card_area, p.inside),
            None => return,
        };
        self.geo.area = area;
        self.geo.detail = None;
        if self.loading {
            ui::message(p, self.geo.x, area.y + 20.0, "Loading channels", "");
        } else if self.model.count() == 0 {
            let hint = if self.model.channel_count() == 0 {
                "Scan for channels in Settings, Live TV"
            } else {
                "No channels in this group"
            };
            ui::message(p, self.geo.x, area.y + 20.0, "Nothing here yet.", hint);
        } else {
            self.layout_phone_cells(env, area);
            if let Some(row) = inside {
                self.draw_phone_guide(st, p, row, area, card);
            }
            self.draw_phone_channels(st, p, area);
        }
        self.draw_typed_number(st, p);
    }

    fn layout_phone_cells(&mut self, env: &Env, area: Rect) {
        let Some(phone) = self.phone.as_mut() else {
            return;
        };
        let top = phone.page.screen.safe[1];
        let pad_top = (area.y - top).max(0.0);
        let w = area.w;
        let inside = phone.inside;
        let now = self.now;
        let model = &self.model;
        let pps = PX_PER_MIN / 60.0;
        if let Some(row) = inside {
            let events = guide_events(model, row, now);
            let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
                phone_page::root(t, w);
                if pad_top > 0.0 {
                    t.spacer().flex(0.0).h(pad_top);
                }
                t.row()
                    .w(w)
                    .h(GUIDE_ROW_H)
                    .gap(Space::None)
                    .align(Align::Center);
                t.custom(Cell::Back.id(), BACK_W, GUIDE_ROW_H).flex(0.0);
                for (bi, e) in events.iter().enumerate() {
                    let bw = (((e.end - e.start) as f32) * pps).max(TOUCH * 2.0);
                    t.custom(Cell::Block(row, bi).id(), bw, GUIDE_ROW_H)
                        .flex(0.0);
                }
                t.end();
                t.end();
            };
            phone.page.layout(env, &mut build);
            return;
        }
        let count = self.model.count();
        let pitch = ROW_H + ROW_GAP;
        let view = area.h.max(ROW_H);
        let offset = phone.page.offset();
        let total = if count == 0 {
            0.0
        } else {
            count as f32 * pitch - ROW_GAP
        };
        let max = (total - view).max(0.0);
        let offset = offset.clamp(0.0, max);
        let first = ((offset / pitch).floor() as usize).min(count);
        let shown = ((view / pitch).ceil() as usize).max(1) + 2;
        let end = (first + shown).min(count);
        let lead = if first == 0 {
            0.0
        } else {
            first as f32 * pitch - ROW_GAP
        };
        let trail = if end >= count {
            0.0
        } else {
            (count - end) as f32 * pitch - ROW_GAP
        };
        let _ = total;
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            phone_page::root(t, w);
            if pad_top > 0.0 {
                t.spacer().flex(0.0).h(pad_top);
            }
            if lead > 0.0 {
                t.spacer().flex(0.0).h(lead);
            }
            for i in first..end {
                let cell = Cell::Channel(i);
                t.row().w(w).h(ROW_H).gap(Space::None).align(Align::Center);
                t.custom(cell.id(), w, ROW_H).flex(1.0);
                t.end();
                if i + 1 < count {
                    t.spacer().flex(0.0).h(ROW_GAP);
                }
            }
            if trail > 0.0 {
                t.spacer().flex(0.0).h(trail);
            }
            t.end();
        };
        phone.page.layout(env, &mut build);
    }

    fn layout_phone(&mut self, env: &Env, st: &mut Stage, labels: &[String]) {
        let sk = ui::skin();
        let Some(p) = self.phone.as_ref() else {
            return;
        };
        let [left, top, _, bottom] = p.page.screen.safe;
        let height = p.page.screen.height;
        let inner = p.page.inner_w();
        let reduced = env.settings.reduced;
        let chip_y = top + PAD;
        let chip_row = Rect::new(left + PAD, chip_y, inner, CHIP_H);
        let inside = p.inside.is_some();
        let card_h = if inside { CARD_H } else { 0.0 };
        let card_y = height - bottom - PAD - card_h;
        let list_y = chip_y + CHIP_H + 16.0;
        let room = (card_y - 16.0 - list_y).max(GUIDE_ROW_H);
        let rows = (((room + GUIDE_GAP) / (GUIDE_ROW_H + GUIDE_GAP)).floor() as usize).max(1);
        let list_h = (rows as f32 * (GUIDE_ROW_H + GUIDE_GAP) - GUIDE_GAP).min(room);
        let area = Rect::new(left + PAD, list_y, inner, list_h);
        let card_area = Rect::new(left + PAD, card_y, inner, card_h);

        self.geo = lp::geometry(&env.layout, false, ROW_H, ROW_GAP);
        self.geo.x = left + PAD;
        self.geo.w = inner;
        self.geo.chips_y = chip_y;
        self.geo.header_y = chip_y + CHIP_H + 2.0;
        self.geo.area = area;
        self.geo.row_h = if inside { GUIDE_ROW_H } else { ROW_H };
        self.geo.gap = GUIDE_GAP;
        self.geo.visible = rows;
        self.geo.ch_w = NOW_W.min(inner * 0.22);
        self.geo.grid_x = self.geo.x + self.geo.ch_w + 8.0;
        self.geo.grid_w = (self.geo.x + inner - self.geo.grid_x).max(100.0);

        let segments: Vec<Segment> = labels.iter().map(|l| Segment::new(l)).collect();
        let selected = self.selected_chip();
        let n = labels.len();
        let view = area.w.max(TOUCH);
        let span = p.span(self.model.window_secs()).max(view);

        let mut seg = sk.theme.segmented;
        seg.height = CHIP_H;
        seg.text_size = CHIP_TEXT;
        seg.track_pad = 0.0;
        let cfg = SegmentedConfig {
            overflow: Overflow::Scroll,
            track: false,
            ..Default::default()
        };
        let measures = measure_segments(&mut st.r, &sk, &segments, &cfg);
        let chips_area = Rect::new(chip_row.x, chip_row.y, chip_row.w, CHIP_H);
        let layout = layout_segments(&seg, &measures, chips_area, &cfg);
        let Some(p) = self.phone.as_mut() else {
            return;
        };
        p.guide_area = area;
        p.card_area = card_area;
        p.chip_row = chip_row;
        if p.chips.len() != n {
            let theme = sk.theme.with_reduced_motion(reduced);
            p.chips = SegmentedState::new(&theme, n, selected);
        }
        let show_focus = self.chips_focus && self.focus_visible;
        p.chips.set_selected(selected);
        p.chips.sync_focus(show_focus.then_some(self.chip));
        p.chips.fit(&layout);
        let offset = p.chips.offset();
        p.chip_draws = layout
            .rects
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let r = r.translate(-offset, 0.0);
                let whole = r.x >= chip_row.x - 0.5 && r.right() <= chip_row.right() + 0.5;
                (i, r, whole)
            })
            .collect();
        p.chip_layout = Some(layout);
        p.x.set_reduced(reduced);
        p.x.set_extent(span, view);
        if !p.x_fit {
            p.x.scroll_to(0.0);
            p.x_fit = true;
        }
    }

    fn draw_phone_chips(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        sk: &glass_bench_ui::Skin,
        labels: &[String],
    ) {
        let Some(phone) = self.phone.as_ref() else {
            return;
        };
        let Some(layout) = &phone.chip_layout else {
            return;
        };
        let segments: Vec<Segment> = labels.iter().map(|l| Segment::new(l)).collect();
        let mut skin = sk.clone();
        skin.theme.segmented.height = CHIP_H;
        skin.theme.segmented.text_size = CHIP_TEXT;
        skin.theme.segmented.track_pad = 0.0;
        let band = phone.chip_row.inflate(2.0);
        for (i, r, whole) in &phone.chip_draws {
            if *whole {
                self.hits.item(*r, Some(band), 0, *i);
            }
        }
        p.push_clip(band);
        segmented_control(p, &skin, &segments, layout, &phone.chips);
        p.pop_clip();
        let _ = st;
    }

    fn show_phone_status(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let inside = self.phone.as_ref().and_then(|p| p.inside);
        let text = if !self.status.is_empty() {
            self.status.clone()
        } else if self.loading {
            "Loading channels".to_string()
        } else if let Some(row) = inside {
            self.model
                .channel(row)
                .map(|c| format!("{} {}", c.number, c.name))
                .unwrap_or_default()
        } else {
            tv_core::count::counted(self.model.count(), "channel")
        };
        st.live_cards
            .status(p, Rect::new(g.x, g.header_y, g.w, 32.0), &text);
    }

    fn draw_phone_channels(&mut self, st: &mut Stage, p: &mut Painter, area: Rect) {
        let Some(mut phone) = self.phone.take() else {
            return;
        };
        let skin = card_skin();
        let focus_on = self.focus_visible && !self.chips_focus;
        let focus_row = self.model.focus_row();
        let now = self.now;
        let pending = self.guide_busy;
        let model = &self.model;
        phone.page.paint(
            p,
            &mut self.hits,
            &mut |p, cell, _at, r| {
                let Cell::Channel(i) = cell else {
                    return;
                };
                let Some(c) = model.channel(i) else {
                    return;
                };
                let focused = focus_on && i == focus_row;
                { crate::live_rows::draw_phone_channel(p, &skin, r, c, now, pending, focused) };
            },
            &mut |p, _targets| {
                if focus_on {
                    let _ = (p, focus_row);
                }
            },
        );
        self.frame_rows = phone.page.targets().len();
        self.phone = Some(phone);
        let _ = st;
    }

    fn draw_phone_guide(&mut self, st: &mut Stage, p: &mut Painter, row: usize, area: Rect, card: Rect) {
        let Some(c) = self.model.channel(row).cloned() else {
            return;
        };
        let skin = ui::skin();
        let events = guide_events(&self.model, row, self.now);
        let m = &self.model;
        let pps = PX_PER_MIN / 60.0;
        let focused = self.phone_block_focus();
        let focus_on = self.focus_visible;
        let now = self.now;
        let Some(mut phone) = self.phone.take() else {
            return;
        };
        let offset = phone.x.offset();
        let grid = Rect::new(self.geo.grid_x, area.y, self.geo.grid_w, area.h);
        let window_start = m.window_start();
        let now_x = grid.x + ((m.now() - window_start) as f32 * pps) - offset;
        phone.page.paint(
            p,
            &mut self.hits,
            &mut |p, cell, _at, r| match cell {
                Cell::Back => {
                    ui::pill(st, p, r.x, r.y + r.h * 0.5 - 22.0, 44.0, "Back", focus_on);
                }
                Cell::Block(_, bi) => {
                    let Some(e) = events.get(bi) else {
                        return;
                    };
                    let x = grid.x + ((e.start - window_start) as f32 * pps) - offset;
                    let br = Rect::new(x, area.y, r.w, r.h);
                    p.push_clip(grid);
                    let lit = focused == Some(bi) && focus_on;
                    glass_bench_ui::epg_block(
                        p,
                        &skin,
                        br,
                        &glass_bench_ui::EpgBlockSpec {
                            title: &e.title,
                            time: &format!(
                                "{} to {}",
                                crate::live::local_hm(e.start),
                                crate::live::local_hm(e.end)
                            ),
                            progress: e.progress_at(now),
                            empty: false,
                            focused: lit,
                            focus: if lit { 1.0 } else { 0.0 },
                            clip: grid,
                        },
                    );
                    p.pop_clip();
                }
                _ => {}
            },
            &mut |p, _t| {
                p.push_clip(grid);
                if events.is_empty() {
                    ui::message(
                        p,
                        grid.x + 8.0,
                        grid.y + 8.0,
                        "No guide data for this channel",
                        "Refresh the guide to read it from the air",
                    );
                }
                glass_bench_ui::epg_now_line(
                    p,
                    now_x,
                    area.y,
                    area.bottom(),
                    crate::theme::Hue::LiveNow.color(),
                );
                p.pop_clip();
            },
        );
        self.phone = Some(phone);
        if card.h > 0.0 {
            self.draw_phone_card(st, p, card, &c, row);
        }
    }

    fn phone_block_focus(&self) -> Option<usize> {
        let p = self.phone.as_ref()?;
        match p.page.focused() {
            Some(Cell::Block(_, b)) => Some(b),
            _ => None,
        }
    }

    fn draw_phone_card(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        r: Rect,
        c: &tv_core::epg::EpgChannel,
        row: usize,
    ) {
        let k = self
            .phone
            .as_ref()
            .map(|ph| ph.page.screen.density / self.io.env.layout.scale)
            .unwrap_or(1.0);
        p.push_scale_about(0.0, 0.0, k);
        st.live_cards.phone_card(p, r, c, self.now, self.guide_busy);
        p.pop_transform();
        let hr = Rect::new(r.x * k, r.y * k, r.w * k, r.h * k);
        self.hits.item(hr, None, 0, 97);
        let _ = row;
    }

    fn phone_block_focus(&self) -> Option<usize> {
        let p = self.phone.as_ref()?;
        match p.page.focused() {
            Some(Cell::Block(_, b)) => Some(b),
            _ => None,
        }
    }

    fn phone_row_window(&self) -> LiveWindow {
        let area = self.geo.area;
        let row_h = self.geo.row_h;
        let gap = self.geo.gap;
        let pitch = row_h + gap;
        let inside = self.phone.as_ref().and_then(|p| p.inside);
        let count = match inside {
            Some(row) => guide_events(&self.model, row, self.now).len(),
            None => self.model.count(),
        };
        let offset = self.phone.as_ref().map(|p| p.page.offset()).unwrap_or(0.0);
        let first = ((offset / pitch).floor() as usize).min(count);
        let visible = (((area.h + gap) / pitch).floor() as usize).max(1);
        let end = (first + visible + 1).min(count);
        let focus = if inside.is_some() {
            self.phone_block_focus().map(|b| b + 1)
        } else {
            (self.focus_visible && !self.chips_focus).then_some(self.model.focus_row())
        };
        LiveWindow {
            first,
            end,
            offset,
            row_h,
            gap,
            focus,
            current: None,
            reduced: false,
        }
    }

    pub fn phone_type_digit(&mut self, c: char) -> bool {
        if self.phone.as_ref().is_some_and(|p| p.inside.is_some()) {
            return false;
        }
        self.type_digit(c)
    }
}

pub(super) fn guide_events(model: &EpgModel, row: usize, now: i64) -> Vec<EpgEvent> {
    model
        .channel(row)
        .</table>