use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Command, Point, TouchPhase};
use glass_bench_core::scroll::{ScrollSnapshot, Scroller};
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Space, Tree};
use tv_core::epg::{BlockKind, HISTORY_SECS, HORIZON_SECS};

use super::*;
use crate::layout::PhoneScreen;
use crate::phone_page::{self, CARD_RADIUS, PAD, PhoneCell, PhonePage, TOUCH};
use crate::stage::Stage;

pub const HEAD_H: f32 = 56.0;
pub const STRIP_H: f32 = 64.0;
pub const STRIP_GAP: f32 = 4.0;
pub const ROW_H: f32 = HEAD_H + STRIP_GAP + STRIP_H;
pub const ROW_GAP: f32 = 12.0;
pub const PX_PER_MIN: f32 = 5.0;
pub const CARD_H: f32 = 156.0;
pub const SIDE_CARD_W: f32 = 320.0;
pub const PANEL_W: f32 = 520.0;
pub const PANEL_H: f32 = 420.0;
pub(super) const READ_SLOT: usize = usize::MAX;
pub(super) const CHIP_TEXT: f32 = 17.0;
const CHIPS_TOP: f32 = 8.0;
const STATUS_H: f32 = 28.0;
const RING_ROOM: f32 = 6.0;
const LEAD: f32 = 0.15;
const PPS: f32 = PX_PER_MIN / 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Channel(usize),
}

impl PhoneCell for Cell {
    fn id(self) -> Id {
        match self {
            Cell::Channel(i) => Id::new("phone-live-channel").index(i as u32),
        }
    }
}

pub struct PhoneLive {
    pub page: PhonePage<Cell>,
    time: Scroller,
    time_held: bool,
    seen_focus: Option<(usize, i64, bool)>,
    list: Rect,
    card: Rect,
    blocks: Vec<(usize, usize, Rect)>,
    refresh_asked: bool,
    read: Option<Rect>,
}

impl phone_page::HasScreen for PhoneLive {
    fn screen_mut(&mut self) -> &mut PhoneScreen {
        &mut self.page.screen
    }
}

impl PhoneLive {
    pub fn new(screen: PhoneScreen) -> PhoneLive {
        PhoneLive {
            page: PhonePage::new(screen),
            time: crate::ui::scroller(),
            time_held: false,
            seen_focus: None,
            list: Rect::default(),
            card: Rect::default(),
            blocks: Vec::new(),
            refresh_asked: false,
            read: None,
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.page.step(dt);
        self.time.step(dt);
    }

    pub fn follow_now(&mut self) {
        self.time_held = false;
    }

    pub fn top_row(&self) -> usize {
        (self.page.offset() / (ROW_H + ROW_GAP)) as usize
    }

    pub fn list_offset(&self) -> f32 {
        self.page.offset()
    }

    pub fn time_offset(&self) -> f32 {
        self.time.offset()
    }

    pub fn list_area(&self) -> Rect {
        self.list
    }

    pub fn card_area(&self) -> Rect {
        self.card
    }

    pub fn read_button(&self) -> Option<Rect> {
        self.read
    }

    pub fn blocks(&self) -> &[(usize, usize, Rect)] {
        &self.blocks
    }

    pub fn channel_heads(&self) -> Vec<(usize, Rect)> {
        self.page
            .targets()
            .iter()
            .map(|(c, r)| {
                let Cell::Channel(i) = *c;
                (i, Rect::new(r.x, r.y, r.w, HEAD_H))
            })
            .collect()
    }

    pub(super) fn keep_in_place(&mut self, focus: (usize, i64, bool)) {
        self.seen_focus = Some(focus);
    }

    pub(super) fn take_refresh(&mut self) -> bool {
        std::mem::take(&mut self.refresh_asked)
    }

    fn arrange(&mut self) {
        let screen = self.page.screen;
        let [left, top, _, bottom] = screen.safe;
        let inner = self.page.inner_w();
        let head = CHIPS_TOP + TOUCH + 4.0 + STATUS_H;
        let list_y = top + head;
        let side = screen.width > screen.height;
        let card_w = if side {
            SIDE_CARD_W.min(inner * 0.42)
        } else {
            inner
        };
        let list_w = if side { inner - card_w - PAD } else { inner };
        let card = if side {
            Rect::new(
                left + PAD + list_w + PAD,
                list_y,
                card_w,
                (screen.height - bottom - PAD - list_y).clamp(TOUCH, CARD_H * 1.5),
            )
        } else {
            Rect::new(
                left + PAD,
                screen.height - bottom - PAD - CARD_H,
                inner,
                CARD_H,
            )
        };
        self.page.head = head;
        self.page.foot = if side {
            bottom
        } else {
            bottom + PAD + CARD_H + PAD
        };
        let list_h = (screen.height - list_y - self.page.foot).max(HEAD_H);
        self.list = Rect::new(left + PAD, list_y, list_w, list_h);
        self.card = card;
    }
}

impl LiveView {
    pub fn phone_on(&self) -> bool {
        self.phone.is_some()
    }

    pub fn phone_screen_facts(&self) -> Option<PhoneScreen> {
        self.phone.as_ref().map(|p| p.page.screen)
    }

    pub fn phone_scale(&self) -> f32 {
        self.phone.as_ref().map_or(1.0, |p| p.page.screen.density)
    }

    pub fn phone_touch(&mut self, phase: TouchPhase) {
        let Some(p) = self.phone.as_mut() else {
            return;
        };
        match phase {
            TouchPhase::Started => {
                p.page.touch(true);
            }
            TouchPhase::Ended => p.refresh_asked |= p.page.touch(false),
            TouchPhase::Cancelled => {
                p.page.touch(false);
            }
            TouchPhase::Moved => {}
        }
    }

    pub(super) fn fit_phone(&mut self) {
        let Some(p) = self.phone.as_mut() else {
            return;
        };
        p.arrange();
        let (list, top) = (p.list, p.page.screen.safe[1]);
        self.geo.x = list.x;
        self.geo.w = list.w;
        self.geo.area = list;
        self.geo.detail = None;
        self.geo.chips_y = top + CHIPS_TOP;
        self.geo.header_y = list.y - STATUS_H - 6.0;
        self.geo.ch_w = list.w;
        self.geo.row_h = ROW_H;
        self.geo.gap = ROW_GAP;
        self.geo.visible = (((list.h + ROW_GAP) / (ROW_H + ROW_GAP)).floor() as usize).max(1);
        self.model.set_window_secs(HORIZON_SECS + HISTORY_SECS);
    }

    pub(super) fn phone_scroll(&mut self, at: Point, dx: f32, dy: f32, touch: bool) -> bool {
        let Some(p) = self.phone.as_mut() else {
            return false;
        };
        if self.panel.is_some() {
            return false;
        }
        let k = p.page.scale().max(f32::EPSILON);
        let at = Point {
            x: at.x / k,
            y: at.y / k,
        };
        self.idle = 0.0;
        if at.y < p.list.y - STATUS_H {
            let (Some(layout), Some(state)) = (&self.chip_layout, self.chip_state.as_mut()) else {
                return false;
            };
            let before = state.offset();
            state.pointer(
                layout,
                &Command::Scroll {
                    at,
                    dx: dx / k,
                    dy: 0.0,
                    touch,
                },
            );
            return state.offset() != before;
        }
        if dx != 0.0 {
            p.time_held = true;
            return crate::page::scroll_by(&mut p.time, dx / k, touch);
        }
        p.page.scroll_or_pull(dy, touch)
    }

    fn follow_phone(&mut self) {
        let Some(p) = self.phone.as_mut() else {
            return;
        };
        let start = self.model.window_start();
        let end = (0..self.model.count())
            .filter_map(|i| self.model.channel(i)?.events.last().map(|e| e.end))
            .max()
            .unwrap_or(start)
            .max(self.model.now() + HISTORY_SECS)
            .min(self.model.window_end());
        let view = p.list.w;
        p.time.set_extent((end - start) as f32 * PPS, view);
        let now_x = (self.model.now() - start) as f32 * PPS;
        if !p.time_held {
            p.time.restore(ScrollSnapshot {
                offset: now_x - view * LEAD,
            });
        }
        let focus = (
            self.model.focus_row(),
            self.model.focus_time(),
            self.chips_focus,
        );
        let before = p.seen_focus;
        if before == Some(focus) || self.chips_focus {
            return;
        }
        let (part, size) = if self.name_focus {
            (0.0, HEAD_H)
        } else {
            (HEAD_H + STRIP_GAP, STRIP_H)
        };
        let top = RING_ROOM + focus.0 as f32 * (ROW_H + ROW_GAP) + part;
        if (before.is_none() && focus.0 == 0) || p.page.reveal_span(top, size) {
            p.seen_focus = Some(focus);
        }
        if before.is_some_and(|b| b.1 != focus.1)
            && let Some(block) = self.model.focused_block()
        {
            let x0 = (block.start - start) as f32 * PPS;
            let x1 = (block.end - start) as f32 * PPS;
            let shown = p.time.target();
            if x0 >= shown + view - TOUCH || x1 <= shown + TOUCH {
                p.time_held = true;
                p.time.scroll_to(x0 - view * LEAD);
            }
        }
    }

    pub(super) fn paint_phone(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        crate::panel::show_backdrop(p, env);
        self.follow_phone();
        let Some(mut phone) = self.phone.take() else {
            return;
        };
        let k = phone.page.screen.density / env.layout.scale;
        phone.read = None;
        if self.panel.is_some() {
            phone.blocks.clear();
            self.hits.begin();
            self.draw_phone_panel(st, p, phone.page.screen, k);
            self.phone = Some(phone);
            return;
        }
        let count = if self.loading { 0 } else { self.model.count() };
        let mut cells = vec![Vec::new()];
        cells.extend((0..count).map(|i| vec![Cell::Channel(i)]));
        phone.page.sync(cells, (0, 0));
        self.layout_phone(env, &mut phone, count);
        self.draw_phone_rows(p, &mut phone);
        let model = &self.model;
        phone.page.clipped(p, &mut |p| {
            for (i, _) in phone.channel_heads() {
                if let (Some(tile), Some(c)) = (
                    phone.page.placed(crate::live_rows::TILE.index(i as u32)),
                    model.channel(i),
                ) {
                    crate::live_paint::show_logo(st, p, tile, c);
                }
            }
        });
        self.frame_rows = phone.page.targets().len();
        for &(row, block, r) in &phone.blocks {
            let at = Rect::new(r.x * k, r.y * k, r.w * k, r.h * k);
            let list = phone.list;
            let clip = Rect::new(list.x * k, list.y * k, list.w * k, list.h * k);
            self.hits.item(at, Some(clip), row + 1, block + 1);
        }
        p.push_scale_about(0.0, 0.0, k);
        self.draw_group_chips(st, p, env, Some(k));
        if phone.page.pulled() > 0.0 {
            let text = if phone.page.pull_armed() {
                "Release to refresh the guide"
            } else {
                "Pull to refresh the guide"
            };
            let at = Rect::new(self.geo.x + 6.0, self.geo.header_y, self.geo.w, STATUS_H);
            st.live_cards.status(p, at, text);
        } else {
            self.show_status(st, p);
        }
        if count > 0 {
            self.draw_phone_card(st, p, &mut phone, k);
        }
        self.draw_typed_number(st, p);
        p.pop_transform();
        self.phone = Some(phone);
    }

    fn layout_phone(&mut self, env: &Env, phone: &mut PhoneLive, count: usize) {
        let w = phone.list.w;
        let pitch = ROW_H + ROW_GAP;
        let total = (count as f32 * pitch - ROW_GAP).max(0.0);
        let offset = phone.page.offset().min((total - phone.list.h).max(0.0));
        let first = ((offset / pitch).floor() as usize).min(count);
        let end = (first + (phone.list.h / pitch).ceil() as usize + 1).min(count);
        let empty = if self.loading {
            Some(("Loading channels", ""))
        } else if count > 0 {
            None
        } else if self.model.channel_count() == 0 {
            Some((
                "Nothing here yet.",
                "Scan for channels in Settings, Live TV",
            ))
        } else {
            Some(("Nothing here yet.", "No channels in this group"))
        };
        let model = &self.model;
        phone
            .page
            .layout(env, &mut |t: &mut Tree, _: &Responses, _: &Query| {
                phone_page::root(t, w);
                phone_page::space(t, RING_ROOM);
                if let Some((title, hint)) = empty {
                    phone_page::space(t, PAD);
                    phone_page::label(t, title, 22.0, w);
                    phone_page::soft(t, hint, 16.0, w);
                }
                if first > 0 {
                    phone_page::space(t, first as f32 * pitch);
                }
                for i in first..end {
                    let Some(c) = model.channel(i) else {
                        continue;
                    };
                    t.col()
                        .id(Cell::Channel(i).id())
                        .w(w)
                        .h(ROW_H)
                        .flex(0.0)
                        .gap(Space::None)
                        .align(Align::Start);
                    crate::live_rows::phone_head(t, i, c, w, HEAD_H);
                    t.end();
                    if i + 1 < count {
                        phone_page::space(t, ROW_GAP);
                    }
                }
                if end < count {
                    phone_page::space(t, (count - end) as f32 * pitch - ROW_GAP);
                }
                t.end();
            });
    }

    fn draw_phone_rows(&mut self, p: &mut Painter, phone: &mut PhoneLive) {
        let mut skin = ui::skin();
        let epg = &mut skin.theme.epg;
        epg.title_size = 16.0;
        epg.time_size = 13.0;
        epg.title_dy = 10.0;
        epg.time_dy = 34.0;
        epg.block_pad = 10.0;
        epg.min_text_w = 48.0;
        epg.min_time_w = 100.0;
        let model = &self.model;
        let pending = self.guide_busy;
        let now = self.now;
        let lit = self.focus_visible && !self.chips_focus;
        let (focus_row, focus_time, on_name) =
            (model.focus_row(), model.focus_time(), self.name_focus);
        let offset = phone.time.offset();
        let start = model.window_start();
        let window = phone.page.window();
        let blocks = &mut phone.blocks;
        blocks.clear();
        phone.page.paint(
            p,
            &mut self.hits,
            &mut |p, cell, _at, r| {
                let Cell::Channel(i) = cell;
                let Some(c) = model.channel(i) else {
                    return;
                };
                let head = Rect::new(r.x, r.y, r.w, HEAD_H);
                ui::look().fill(p, head, CARD_RADIUS, glass_bench_ui::Tone::Paper, 0.10);
                if lit && on_name && i == focus_row {
                    glass_bench_ui::focus_ring(p, &skin, r, CARD_RADIUS, 1.0);
                }
                let strip = Rect::new(r.x, head.bottom() + STRIP_GAP, r.w, STRIP_H);
                let seen_top = strip.y.max(window.y);
                let seen_h = (strip.bottom().min(window.bottom()) - seen_top).max(0.0);
                p.push_clip(strip);
                for (bi, b) in model.blocks(i).iter().enumerate() {
                    let x0 = strip.x + (b.start - start) as f32 * PPS - offset;
                    let x1 = strip.x + (b.end - start) as f32 * PPS - offset;
                    let left = x0.max(strip.x);
                    let right = x1.min(strip.right());
                    if right - left < 1.0 {
                        continue;
                    }
                    let br = Rect::new(left + 1.0, strip.y, (right - left - 2.0).max(1.0), STRIP_H);
                    let focused =
                        !on_name && i == focus_row && focus_time >= b.start && focus_time < b.end;
                    let (title, time) = crate::live_paint::block_text(c, b, pending);
                    let progress = match b.kind {
                        BlockKind::Event(e) => c.events[e].progress_at(now),
                        BlockKind::NoGuide => None,
                    };
                    glass_bench_ui::epg_block(
                        p,
                        &skin,
                        br,
                        &glass_bench_ui::EpgBlockSpec {
                            title: &title,
                            time: &time,
                            progress,
                            empty: b.kind == BlockKind::NoGuide,
                            focused,
                            focus: if focused && lit { 1.0 } else { 0.0 },
                            clip: strip,
                        },
                    );
                    if seen_h > 0.0 {
                        blocks.push((i, bi, Rect::new(left, seen_top, right - left, seen_h)));
                    }
                }
                let now_x = strip.x + (now - start) as f32 * PPS - offset;
                if (strip.x..strip.right()).contains(&now_x) {
                    glass_bench_ui::epg_now_line(
                        p,
                        now_x,
                        strip.y,
                        strip.bottom(),
                        crate::theme::Hue::LiveNow.color(),
                    );
                }
                p.pop_clip();
            },
            &mut |_, _| {},
        );
    }

    fn draw_phone_panel(&mut self, st: &mut Stage, p: &mut Painter, s: PhoneScreen, k: f32) {
        let [left, top, right, bottom] = s.safe;
        let inner = (s.width - left - right - PAD * 2.0).max(TOUCH);
        let w = inner.min(PANEL_W);
        let y = top + TOUCH + PAD * 0.5;
        let h = (s.height - bottom - PAD * 0.5 - y).min(PANEL_H);
        let r = Rect::new(left + PAD + (inner - w) * 0.5, y, w, h);
        p.push_scale_about(0.0, 0.0, k);
        self.draw_panel(st, p, r, k);
        p.pop_transform();
    }

    fn draw_phone_card(&mut self, st: &mut Stage, p: &mut Painter, phone: &mut PhoneLive, k: f32) {
        let r = phone.card;
        let Some(c) = self.model.focused_channel() else {
            return;
        };
        let event = self.model.focused_event();
        let unread = !c.events.iter().any(|e| e.end > self.now);
        let empty = unread.then_some(&self.empty_text);
        ui::look().fill(p, r, CARD_RADIUS, glass_bench_ui::Tone::Paper, 0.10);
        let inner = r.inflate(-12.0);
        let card = crate::live_cards::PhoneCard {
            channel: c,
            event,
            now: self.now,
            pending: self.guide_busy,
            empty,
        };
        st.live_cards.phone_card(p, inner, &card);
        if unread {
            let label = if self.refresh_job.is_some() {
                "Reading this channel"
            } else {
                "Read this channel now"
            };
            let y = inner.bottom() - TOUCH;
            let w = ui::pill(st, p, inner.x, y, TOUCH, label, false);
            let button = Rect::new(inner.x, y, w, TOUCH);
            phone.read = Some(button);
            let at = Rect::new(button.x * k, button.y * k, button.w * k, button.h * k);
            self.hits.item(at, None, 0, READ_SLOT);
        }
    }
}
