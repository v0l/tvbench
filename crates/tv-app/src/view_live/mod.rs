mod input;
mod jobs;
mod keys;
mod paint;
pub mod phone;

use glass_bench_core::focus::{FocusGrid, Jump, Key, Nav, RowSpec};
use glass_bench_core::geom::Rect;
use glass_bench_core::scroll::{ScrollSnapshot, ScrollSource, Scroller};
use glass_bench_render::{Painter, TextStyle};
use glass_bench_ui::{
    ListMetrics, Overflow, Segment, SegmentedConfig, SegmentedState, layout_segments,
    measure_segments, segmented_control,
};
use tv_core::epg::{BlockKind, EpgEvent, EpgModel};
use tv_core::media::{MediaId, SignalReading};
use tv_core::metadata::enricher::ProgrammeOutcome;
use tv_core::scroll::{ScrollSpec, scroll_target};

use crate::app::Env;
use crate::data::LiveEntry;
use crate::jobs::Job;
use crate::layout::Layout;
use crate::live::{epg_channels, epg_events};
use crate::live_paint::{self as lp, DetailLook, Geo};
use crate::live_rows::Window as LiveWindow;
use crate::stage::Stage;
use crate::ui;
use crate::view_home::Outcome;
use glass_bench_core::router::Hits;

pub const GROUP_CHIPS: usize = 7;
const BATCH: usize = 48;
const AUTO_IDLE_SECS: f32 = 20.0;
const AUTO_EVERY: std::time::Duration = std::time::Duration::from_secs(1800);
const ENTRY_SECS: f32 = 2.0;
pub const ENCRYPTED_REASON: &str = "Encrypted, needs a card or subscription this box cannot read";

pub const PAST_REASON: &str = "That programme is over";
pub const NO_GUIDE_YET: &str = "No guide yet, loading";

type GuideJob = Job<Vec<(MediaId, Vec<tv_core::media::Programme>)>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub row: usize,
    pub event: usize,
}

pub type MetadataWants = (
    Vec<(String, Vec<String>)>,
    Vec<(String, Vec<tv_core::metadata::programme::ProgrammeQuery>)>,
);

pub struct LiveView {
    pub model: EpgModel,
    pub loading: bool,
    lineup_job: Option<Job<Vec<LiveEntry>>>,
    guide_job: Option<GuideJob>,
    logo_job: Option<Job<Vec<(MediaId, String)>>>,
    prog_job: Option<((usize, usize), Job<ProgrammeOutcome>)>,
    prog_info: Option<((usize, usize), tv_core::metadata::programme::ProgrammeInfo)>,
    prog_asked: Option<(usize, usize)>,
    refresh_job: Option<Job<Result<String, String>>>,
    signal_job: Option<Job<Option<SignalReading>>>,
    pub signal: Option<SignalReading>,
    signal_age: f32,
    pub status: String,
    pub chips_focus: bool,
    pub chip: usize,
    pub chip_draws: Vec<(usize, Rect, bool)>,
    pub chip_band: Rect,
    chip_state: Option<SegmentedState>,
    chip_layout: Option<glass_bench_ui::SegmentedLayout>,
    chip_fitted: Option<(usize, Option<usize>)>,
    pub force_list: bool,
    pub programmes_row: Option<usize>,
    pub prog_sel: usize,
    pub phone: Option<Box<phone::PhoneLive>>,
    pub focus_visible: bool,
    pub grid: FocusGrid,
    hits: Hits,
    io: crate::page::PageIo,
    pub geo: Geo,
    stacked: bool,
    scroll: Scroller,
    anchor: f32,
    follow: bool,
    held_px: Option<f32>,
    last_focus_row: usize,
    entry: String,
    entry_age: f32,
    watching: bool,
    idle: f32,
    auto: tv_core::retry::Backoff,
    auto_clock: std::time::Duration,
    now: i64,
    clock: f32,
    pub refreshes_started: usize,
    pub refresh_asked: Vec<MediaId>,
    read_focus: bool,
    pub frame_rows: usize,
    pub panel: Option<Panel>,
    view_changed: Option<bool>,
    seen_generation: u64,
    reads_its_lineup: bool,
    guide_line: String,
    guide_busy: bool,
    empty_text: (String, String),
    pub reads_scoped: usize,
    reload_guides: bool,
    name_focus: bool,
    last_played: Option<MediaId>,
    clock_at: Option<i64>,
}

impl LiveView {
    pub fn new(env: &Env) -> LiveView {
        let mut v = LiveView::blank(crate::view_details::now_secs());
        v.force_list = env.settings.live.list;
        v.seen_generation = env.guide_view.generation;
        v.lineup_job = Some(env.data.lineup_job());
        v.loading = true;
        v.reads_its_lineup = true;
        v
    }

    pub fn with_entries(entries: Vec<LiveEntry>, now: i64) -> LiveView {
        let mut v = LiveView::blank(now);
        v.model = EpgModel::new(epg_channels(&entries), now, 3 * 3600);
        v.loading = false;
        v.rebuild_grid();
        v
    }

    pub fn with_model(model: EpgModel) -> LiveView {
        let now = model.now();
        let mut v = LiveView::blank(now);
        v.model = model;
        v.loading = false;
        v.rebuild_grid();
        v
    }

    fn blank(now: i64) -> LiveView {
        let lay = Layout::design();
        LiveView {
            model: EpgModel::new(Vec::new(), now, 3 * 3600),
            loading: false,
            lineup_job: None,
            guide_job: None,
            logo_job: None,
            prog_job: None,
            prog_info: None,
            prog_asked: None,
            refresh_job: None,
            signal_job: None,
            signal: None,
            signal_age: 99.0,
            status: String::new(),
            chips_focus: false,
            chip: 0,
            chip_draws: Vec::new(),
            chip_band: Rect::new(0.0, 0.0, 0.0, 0.0),
            chip_state: None,
            chip_layout: None,
            chip_fitted: None,
            force_list: false,
            programmes_row: None,
            prog_sel: 0,
            phone: None,
            focus_visible: true,
            grid: FocusGrid::new(vec![RowSpec::strip(GROUP_CHIPS + 2)]),
            hits: crate::ui::hits(),
            io: crate::page::PageIo::default(),
            geo: lp::geometry(&lay, true, lp::GRID_ROW_H, lp::GRID_GAP),
            stacked: false,
            scroll: crate::ui::scroller(),
            anchor: tv_core::scroll::ANCHOR,
            follow: true,
            held_px: None,
            last_focus_row: usize::MAX,
            entry: String::new(),
            entry_age: 0.0,
            watching: false,
            idle: 0.0,
            auto: tv_core::retry::Backoff::new(AUTO_EVERY),
            auto_clock: std::time::Duration::ZERO,
            now,
            clock: 0.0,
            refreshes_started: 0,
            refresh_asked: Vec::new(),
            read_focus: false,
            frame_rows: 0,
            panel: None,
            view_changed: None,
            seen_generation: 0,
            reads_its_lineup: false,
            guide_line: String::new(),
            guide_busy: false,
            empty_text: (String::new(), String::new()),
            reads_scoped: 0,
            reload_guides: false,
            name_focus: false,
            last_played: None,
            clock_at: None,
        }
    }

    fn clock_now(&self) -> i64 {
        self.clock_at.unwrap_or_else(crate::view_details::now_secs)
    }

    pub fn set_clock(&mut self, secs: i64) {
        self.clock_at = Some(secs);
    }

    pub fn set_playing(&mut self, id: Option<MediaId>) {
        if id.is_some() {
            self.last_played = id;
        }
    }

    fn return_from_playback(&mut self) {
        let was_following = self.model.following();
        self.panel = None;
        self.now = self.clock_now();
        self.model.set_now(self.now);
        let row = self
            .last_played
            .as_ref()
            .and_then(|id| self.model.row_of(id));
        if let Some(row) = row {
            self.model.jump_to_row(row);
            self.chips_focus = false;
        }
        self.name_focus = false;
        if was_following {
            self.model.follow_now();
            if let Some(p) = self.phone.as_mut() {
                p.follow_now();
            }
        }
        self.sync_grid();
    }

    pub fn list_mode(&self) -> bool {
        self.stacked || self.force_list
    }

    fn on_grid(&self) -> bool {
        self.phone.is_some() || !self.list_mode()
    }

    pub fn group_chips(&self) -> usize {
        self.model.groups_present().len()
    }

    pub fn selected_chip(&self) -> usize {
        self.model
            .groups_present()
            .iter()
            .position(|x| *x == self.model.group())
            .unwrap_or(0)
    }

    pub fn chip_count(&self) -> usize {
        let n = self.group_chips() + 1;
        if self.stacked { n } else { n + 1 }
    }

    pub fn chip_label(&self, i: usize) -> String {
        let groups = self.model.groups_present();
        if let Some(g) = groups.get(i) {
            return g.label().to_string();
        }
        if i == groups.len() {
            if self.refresh_job.is_some() {
                "Reading guide".to_string()
            } else {
                "Refresh guide".to_string()
            }
        } else if self.force_list {
            "Guide grid".to_string()
        } else {
            "Channel list".to_string()
        }
    }

    pub fn guide_status(&self) -> &str {
        &self.guide_line
    }

    pub fn take_view_change(&mut self) -> Option<bool> {
        self.view_changed.take()
    }

    pub fn toggle_view(&mut self) {
        self.force_list = !self.force_list;
        self.view_changed = Some(self.force_list);
        self.follow = true;
        self.panel = None;
        if !self.force_list && self.model.count() > 0 {
            let row = self.model.focus_row();
            self.model.focus_block_at(row, self.now);
        }
    }

    pub fn entry_text(&self) -> &str {
        &self.entry
    }

    pub fn is_refreshing(&self) -> bool {
        self.refresh_job.is_some()
    }

    pub fn mark_refreshing_for_test(&mut self) {
        self.refresh_job = Some(Job::spawn(std::time::Duration::from_secs(60), |ctx| {
            while !ctx.cancel.is_cancelled() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err("cancelled".to_string())
        }));
    }

    pub fn set_watching(&mut self, on: bool) {
        let was = self.watching;
        self.watching = on;
        if was && !on {
            self.return_from_playback();
        }
        if on {
            self.stop_refresh();
        }
    }

    pub fn stop_refresh(&mut self) {
        if let Some(j) = self.refresh_job.take() {
            j.cancel();
            self.status = "Guide refresh paused while you watch".to_string();
        }
    }

    pub fn rebuild_grid(&mut self) {
        let mut rows = vec![RowSpec::strip(self.chip_count())];
        for _ in 0..self.model.count() {
            rows.push(RowSpec::strip(1));
        }
        self.grid = FocusGrid::new(rows);
        self.sync_grid();
    }

    fn sync_grid(&mut self) {
        if self.chips_focus || self.model.count() == 0 {
            self.grid.set_focus(0, self.chip);
            return;
        }
        let row = self.model.focus_row();
        let blocks = self.model.blocks(row);
        self.grid.set_row_len(row + 1, blocks.len() + 1);
        let at = if !self.on_grid() || self.name_focus {
            0
        } else {
            blocks
                .iter()
                .position(|b| self.model.focus_time() >= b.start && self.model.focus_time() < b.end)
                .map(|i| i + 1)
                .unwrap_or(0)
        };
        self.grid.set_focus(row + 1, at);
    }

    fn fit(&mut self, env: &Env) {
        let lay = env.layout;
        self.anchor = crate::ui::scroll_anchor();
        self.sync_phone(env);
        self.stacked = lay.stacked() || self.phone.is_some();
        let list = self.list_mode();
        self.geo = if list {
            lp::geometry(&lay, false, lp::LIST_ROW_H, lp::LIST_GAP)
        } else {
            lp::geometry(&lay, true, lp::GRID_ROW_H, lp::GRID_GAP)
        };
        if self.programmes_row.is_some() {
            self.geo = lp::geometry(&lay, false, lp::PROG_ROW_H, lp::LIST_GAP);
        }
        self.anchor = lay.anchor_within(self.geo.area.y, self.geo.area.h);
        if !list {
            self.model.set_window_secs(lp::window_for(self.geo.grid_w));
        }
        if self.chip >= self.chip_count() {
            self.chip = self.chip_count() - 1;
        }
        self.fit_phone();
    }

    fn sync_phone(&mut self, env: &Env) {
        let was = self.phone.is_some();
        crate::phone_page::switch(&mut self.phone, env, "live", phone::PhoneLive::new);
        if !was && self.phone.is_some() {
            self.programmes_row = None;
            self.panel = None;
            self.chip_fitted = None;
        }
    }

    fn programme_events(&self) -> Vec<EpgEvent> {
        let Some(row) = self.programmes_row else {
            return Vec::new();
        };
        self.model
            .channel(row)
            .map(|c| {
                c.events
                    .iter()
                    .filter(|e| e.end > self.now)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn row_count(&self) -> usize {
        if self.programmes_row.is_some() {
            self.programme_events().len()
        } else {
            self.model.count()
        }
    }

    fn focus_index(&self) -> usize {
        if self.programmes_row.is_some() {
            self.prog_sel
        } else {
            self.model.focus_row()
        }
    }

    fn metrics(&self) -> ListMetrics {
        ListMetrics::new(self.row_count(), self.geo.row_h, self.geo.gap, 1)
    }

    fn scroll_goal(&self) -> f32 {
        let m = self.metrics();
        scroll_target(
            &self.scroll_spec(),
            m.row_top(self.focus_index()),
            m.row_h(),
        )
    }

    fn scroll_spec(&self) -> ScrollSpec {
        let m = self.metrics();
        let last = m.row_top(m.count().saturating_sub(1));
        ScrollSpec::new(m.content_height(), self.geo.area.h, self.anchor)
            .end_at_anchor()
            .last_row(last, m.row_h())
    }

    pub fn hold_scroll_rows(&mut self, rows: f32) {
        self.held_px = Some(rows);
    }

    pub(super) fn sync_extent(&mut self) {
        let extent = self.scroll_spec().extent();
        self.scroll.set_extent(extent, self.geo.area.h);
    }

    pub fn scroll_offset(&self) -> f32 {
        self.scroll.offset()
    }

    pub fn visible_range(&self) -> std::ops::Range<usize> {
        if let Some(p) = &self.phone {
            let top = p.top_row().min(self.model.count());
            return top..(top + self.geo.visible + 1).min(self.model.count());
        }
        self.metrics()
            .visible(self.scroll.offset(), self.geo.area.h)
    }

    fn tune(&self) -> Outcome {
        match self.model.focused_channel() {
            Some(c) if c.encrypted => Outcome::Toast(ENCRYPTED_REASON.to_string()),
            Some(c) => Outcome::PlayLive(c.id.clone()),
            None => Outcome::None,
        }
    }

    pub fn toggle_favourite(&mut self, env: &Env) -> bool {
        let row = self.model.focus_row();
        let Some((id, on)) = self.model.toggle_favourite(row) else {
            return false;
        };
        env.data.set_channel_favourite(&id, on);
        self.rebuild_grid();
        self.follow = true;
        true
    }

    pub fn activate_chip(&mut self, i: usize, env: &Env) -> Outcome {
        let groups = self.model.groups_present();
        if let Some(g) = groups.get(i) {
            self.model.set_group(*g);
            self.rebuild_grid();
            self.scroll.restore(ScrollSnapshot { offset: 0.0 });
            self.follow = true;
            return Outcome::None;
        }
        if i == groups.len() {
            self.start_refresh(
                env,
                "Reading the guide from the air",
                self.model.focus_row(),
            );
        } else {
            self.toggle_view();
        }
        Outcome::None
    }

    fn refresh_ids(&self, row: usize) -> Vec<MediaId> {
        let from = row.saturating_sub(self.geo.visible);
        self.model.row_ids(from, from + self.geo.visible * 3)
    }

    fn guide_row_asked(&self) -> Option<usize> {
        self.programmes_row
            .or_else(|| self.phone.as_ref().map(|_| self.model.focus_row()))
    }

    pub fn read_this_channel(&mut self, env: &Env) -> Outcome {
        if self.watching {
            return Outcome::Toast("Guide reading is off while you watch".to_string());
        }
        if self.refresh_job.is_some() {
            return Outcome::None;
        }
        let Some(row) = self.guide_row_asked() else {
            return Outcome::None;
        };
        let ids = self.model.row_ids(row, row + 1);
        if ids.is_empty() {
            return Outcome::None;
        }
        self.refresh_job = Some(env.data.refresh_guide_job(ids));
        self.refreshes_started += 1;
        self.reads_scoped += 1;
        self.status = "Reading this channel from the air".to_string();
        Outcome::None
    }

    fn start_refresh(&mut self, env: &Env, note: &str, row: usize) {
        if self.watching || self.refresh_job.is_some() {
            return;
        }
        let ids = self.refresh_ids(row);
        if ids.is_empty() {
            return;
        }
        self.refresh_asked = ids.clone();
        self.refresh_job = Some(env.data.refresh_guide_job(ids));
        self.refreshes_started += 1;
        self.status = note.to_string();
    }
}
