use glass_bench_render::{Painter, TextStyle};
use glass_bench_ui::ListMetrics;
use tv_core::epg::{BlockKind, EpgEvent, EpgModel};
use tv_core::metadata::enricher::ProgrammeOutcome;
use tv_core::focus::{FocusGrid, Jump, Key, Nav, RowSpec};
use tv_core::geom::Rect;
use tv_core::media::{MediaId, SignalReading};
use tv_core::motion::{Tween, curve};
use tv_core::scroll::{ScrollSpec, scroll_target};

use crate::app::Env;
use crate::data::LiveEntry;
use crate::jobs::Job;
use crate::layout::Layout;
use crate::live::{epg_channels, epg_events};
use crate::live_paint::{self as lp, DetailLook, Geo, ListRowLook, RowLook};
use crate::pointer::{Hits, Indicator, Pointable};
use crate::stage::Stage;
use crate::ui::{self, paper, txt};
use crate::view_home::Outcome;

pub const GROUP_CHIPS: usize = 7;
const BATCH: usize = 48;
const AUTO_IDLE_SECS: f32 = 20.0;
const AUTO_EVERY_SECS: f32 = 1800.0;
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
    pub force_list: bool,
    pub programmes_row: Option<usize>,
    pub prog_sel: usize,
    pub focus_visible: bool,
    pub grid: FocusGrid,
    hits: Hits,
    pub geo: Geo,
    stacked: bool,
    scroll: Tween,
    follow: bool,
    held_px: Option<f32>,
    last_focus_row: usize,
    entry: String,
    entry_age: f32,
    watching: bool,
    idle: f32,
    auto_in: f32,
    now: i64,
    clock: f32,
    pub refreshes_started: usize,
    pub frame_rows: usize,
    pub panel: Option<Panel>,
    view_changed: Option<bool>,
    seen_generation: u64,
    guide_line: String,
    guide_busy: bool,
    empty_text: (String, String),
    pub reads_scoped: usize,
    reload_guides: bool,
    name_focus: bool,
    last_played: Option<MediaId>,
    clock_offset: i64,
}

impl LiveView {
    pub fn new(env: &Env) -> LiveView {
        let mut v = LiveView::blank(crate::view_details::now_secs());
        v.force_list = env.settings.live.list;
        v.seen_generation = env.guide_view.generation;
        v.lineup_job = Some(env.data.lineup_job());
        v.loading = true;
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
            force_list: false,
            programmes_row: None,
            prog_sel: 0,
            focus_visible: true,
            grid: FocusGrid::new(vec![RowSpec::strip(GROUP_CHIPS + 2)]),
            hits: Hits::default(),
            geo: lp::geometry(&lay, true, lp::GRID_ROW_H, lp::GRID_GAP),
            stacked: false,
            scroll: Tween::new(0.0),
            follow: true,
            held_px: None,
            last_focus_row: usize::MAX,
            entry: String::new(),
            entry_age: 0.0,
            watching: false,
            idle: 0.0,
            auto_in: 0.0,
            now,
            clock: 0.0,
            refreshes_started: 0,
            frame_rows: 0,
            panel: None,
            view_changed: None,
            seen_generation: 0,
            guide_line: String::new(),
            guide_busy: false,
            empty_text: (String::new(), String::new()),
            reads_scoped: 0,
            reload_guides: false,
            name_focus: false,
            last_played: None,
            clock_offset: 0,
        }
    }

    fn clock_now(&self) -> i64 {
        crate::view_details::now_secs() + self.clock_offset
    }

    pub fn set_clock_offset(&mut self, secs: i64) {
        self.clock_offset = secs;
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
        }
        self.sync_grid();
    }

    pub fn list_mode(&self) -> bool {
        self.stacked || self.force_list
    }

    pub fn group_chips(&self) -> usize {
        self.model.groups_present().len()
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
        let at = if self.list_mode() || self.name_focus {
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

    fn fit(&mut self, lay: &Layout) {
        self.stacked = lay.stacked();
        let list = self.list_mode();
        self.geo = if list {
            lp::geometry(lay, false, lp::LIST_ROW_H, lp::LIST_GAP)
        } else {
            lp::geometry(lay, true, lp::GRID_ROW_H, lp::GRID_GAP)
        };
        if self.programmes_row.is_some() {
            self.geo = lp::geometry(lay, false, lp::PROG_ROW_H, lp::LIST_GAP);
        }
        if !list {
            self.model.set_window_secs(lp::window_for(self.geo.grid_w));
        }
        if self.chip >= self.chip_count() {
            self.chip = self.chip_count() - 1;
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

    fn scroll_goal(&self, lay: &Layout) -> f32 {
        let m = self.metrics();
        let spec = ScrollSpec::new(m.content_height(), self.geo.area.h, lay.anchor);
        scroll_target(&spec, m.row_top(self.focus_index()), m.row_h())
    }

    pub fn hold_scroll_rows(&mut self, rows: f32) {
        self.held_px = Some(rows);
    }

    pub fn scroll_offset(&self) -> f32 {
        self.scroll.value()
    }

    pub fn visible_range(&self) -> std::ops::Range<usize> {
        self.metrics().visible(self.scroll.value(), self.geo.area.h)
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
            self.scroll.snap(0.0);
            self.follow = true;
            return Outcome::None;
        }
        if i == groups.len() {
            self.start_refresh(env, "Reading the guide from the air");
        } else {
            self.toggle_view();
        }
        Outcome::None
    }

    fn refresh_ids(&self) -> Vec<MediaId> {
        let from = self.model.focus_row().saturating_sub(self.geo.visible);
        self.model.row_ids(from, from + self.geo.visible * 3)
    }

    pub fn read_this_channel(&mut self, env: &Env) -> Outcome {
        if self.watching {
            return Outcome::Toast("Guide reading is off while you watch".to_string());
        }
        if self.refresh_job.is_some() {
            return Outcome::None;
        }
        let Some(row) = self.programmes_row else {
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

    fn start_refresh(&mut self, env: &Env, note: &str) {
        if self.watching || self.refresh_job.is_some() {
            return;
        }
        let ids = self.refresh_ids();
        if ids.is_empty() {
            return;
        }
        self.refresh_job = Some(env.data.refresh_guide_job(ids));
        self.refreshes_started += 1;
        self.status = note.to_string();
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.fit(&env.layout);
        self.idle = 0.0;
        self.entry.clear();
        let out = if self.loading {
            match key {
                Key::Up => Outcome::FocusMenu,
                Key::Back => Outcome::Back,
                _ => Outcome::None,
            }
        } else if self.panel.is_some() {
            self.press_panel(key)
        } else if self.programmes_row.is_some() {
            self.press_programmes(key, env)
        } else if self.chips_focus {
            self.press_chips(key, env)
        } else if self.list_mode() {
            self.press_list(key)
        } else {
            self.press_grid(key)
        };
        self.sync_grid();
        out
    }

    fn press_chips(&mut self, key: Key, env: &Env) -> Outcome {
        let n = self.chip_count();
        match key {
            Key::Left => {
                self.chip = self.chip.saturating_sub(1);
                Outcome::None
            }
            Key::Right => {
                self.chip = (self.chip + 1).min(n - 1);
                Outcome::None
            }
            Key::Down => {
                if self.model.count() > 0 {
                    self.chips_focus = false;
                }
                Outcome::None
            }
            Key::Up => Outcome::FocusMenu,
            Key::Select => self.activate_chip(self.chip, env),
            Key::Back => Outcome::Back,
        }
    }

    fn press_grid(&mut self, key: Key) -> Outcome {
        let from_name = self.name_focus;
        if key != Key::Select {
            self.name_focus = false;
        }
        if from_name && key == Key::Right {
            return Outcome::None;
        }
        match key {
            Key::Up => {
                if !self.model.up() {
                    self.chips_focus = true;
                }
                Outcome::None
            }
            Key::Down => {
                self.model.down();
                Outcome::None
            }
            Key::Left => {
                if !self.model.left() {
                    self.name_focus = true;
                }
                Outcome::None
            }
            Key::Right => {
                self.model.right();
                Outcome::None
            }
            Key::Select => self.select_in_grid(),
            Key::Back => Outcome::Back,
        }
    }

    fn select_in_grid(&mut self) -> Outcome {
        if self.name_focus {
            return self.tune();
        }
        let Some(block) = self.model.focused_block() else {
            return self.tune();
        };
        let BlockKind::Event(i) = block.kind else {
            return self.tune();
        };
        let Some(e) = self.model.focused_channel().and_then(|c| c.events.get(i)) else {
            return self.tune();
        };
        if e.end <= self.now {
            let id = self.model.focused_channel().map(|c| c.id.clone());
            if id.is_some() && id == self.last_played {
                self.model.follow_now();
            }
            return Outcome::Toast(PAST_REASON.to_string());
        }
        if e.start > self.now {
            self.panel = Some(Panel {
                row: self.model.focus_row(),
                event: i,
            });
            return Outcome::None;
        }
        self.tune()
    }

    fn press_panel(&mut self, key: Key) -> Outcome {
        match key {
            Key::Select => {
                self.panel = None;
                self.tune()
            }
            Key::Back => {
                self.panel = None;
                Outcome::None
            }
            _ => Outcome::None,
        }
    }

    fn press_list(&mut self, key: Key) -> Outcome {
        match key {
            Key::Up => {
                if !self.model.up() {
                    self.chips_focus = true;
                }
                Outcome::None
            }
            Key::Down => {
                self.model.down();
                Outcome::None
            }
            Key::Left | Key::Right => Outcome::None,
            Key::Select => {
                if self.stacked {
                    self.open_programmes();
                    Outcome::None
                } else {
                    self.tune()
                }
            }
            Key::Back => Outcome::Back,
        }
    }

    fn open_programmes(&mut self) {
        if self.model.count() == 0 {
            return;
        }
        self.programmes_row = Some(self.model.focus_row());
        self.prog_sel = 0;
        self.follow = true;
        self.scroll.snap(0.0);
    }

    fn press_programmes(&mut self, key: Key, env: &Env) -> Outcome {
        let n = self.programme_events().len();
        if n == 0 && key == Key::Select {
            return self.read_this_channel(env);
        }
        match key {
            Key::Up => {
                if self.prog_sel == 0 {
                    return Outcome::FocusMenu;
                }
                self.prog_sel -= 1;
                Outcome::None
            }
            Key::Down => {
                if self.prog_sel + 1 < n {
                    self.prog_sel += 1;
                }
                Outcome::None
            }
            Key::Select => self.tune(),
            Key::Back => {
                self.programmes_row = None;
                self.follow = true;
                self.scroll.snap(0.0);
                Outcome::None
            }
            _ => Outcome::None,
        }
    }

    pub fn type_digit(&mut self, c: char) -> bool {
        if !c.is_ascii_digit() || self.loading || self.programmes_row.is_some() {
            return false;
        }
        if self.entry.len() >= 4 {
            self.entry.clear();
        }
        self.entry.push(c);
        self.entry_age = 0.0;
        self.idle = 0.0;
        self.chips_focus = false;
        if let Ok(n) = self.entry.parse::<u32>() {
            self.model.jump_to_number(n);
        }
        self.sync_grid();
        true
    }

    pub fn page(&mut self, forward: bool) {
        let rows = self.geo.visible.saturating_sub(1).max(1);
        if self.programmes_row.is_some() {
            let n = self.programme_events().len();
            self.prog_sel = if forward {
                (self.prog_sel + rows).min(n.saturating_sub(1))
            } else {
                self.prog_sel.saturating_sub(rows)
            };
            return;
        }
        if self.chips_focus && forward && self.model.count() > 0 {
            self.chips_focus = false;
        }
        self.model.page(forward, rows);
        self.sync_grid();
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        self.fit(&env.layout);
        self.clock += dt;
        if self.clock >= 1.0 {
            self.clock = 0.0;
            self.now = self.clock_now();
            self.model.set_now(self.now);
        }
        self.scroll.step(dt);
        self.entry_age += dt;
        if self.entry_age >= ENTRY_SECS {
            self.entry.clear();
        }
        self.poll_lineup(env);
        self.sync_guide_status(env);
        self.poll_guides();
        self.poll_programme(env);
        self.poll_logos();
        self.poll_refresh();
        self.start_guide_batch(env);
        self.poll_signal(dt, env);
        self.maybe_auto_refresh(dt, env);
        self.sync_grid();
    }

    fn poll_lineup(&mut self, env: &Env) {
        let Some(job) = &mut self.lineup_job else {
            return;
        };
        match job.poll() {
            Some(list) => {
                self.lineup_job = None;
                self.loading = false;
                self.model = EpgModel::new(epg_channels(&list), self.now, 3 * 3600);
                let wanted: Vec<(MediaId, String)> = self
                    .model
                    .channels()
                    .iter()
                    .filter(|c| !c.radio)
                    .map(|c| (c.id.clone(), c.name.clone()))
                    .collect();
                self.logo_job = Some(env.data.logos_job(wanted));
                self.fit(&env.layout);
                self.rebuild_grid();
                self.auto_in = 0.0;
            }
            None if !job.is_pending() => {
                self.lineup_job = None;
                self.loading = false;
            }
            None => {}
        }
    }

    fn poll_logos(&mut self) {
        let Some(job) = &mut self.logo_job else {
            return;
        };
        match job.poll() {
            Some(list) => {
                self.logo_job = None;
                self.model.set_logos(&list);
            }
            None if !job.is_pending() => self.logo_job = None,
            None => {}
        }
    }

    fn poll_programme(&mut self, env: &Env) {
        let Some(panel) = self.panel.clone() else {
            self.prog_asked = None;
            self.prog_job = None;
            return;
        };
        let key = (panel.row, panel.event);
        if self.prog_asked != Some(key) {
            self.prog_asked = Some(key);
            self.prog_job = None;
            self.prog_info = None;
            let Some(c) = self.model.channel(panel.row) else {
                return;
            };
            let Some(e) = c.events.get(panel.event) else {
                return;
            };
            let q = tv_core::metadata::programme::ProgrammeQuery {
                title: e.title.clone(),
                description: e.description.clone(),
                genre: e.genre.clone(),
                crid_series: e.crid_series.clone(),
                crid_episode: e.crid_episode.clone(),
            };
            let source = c.id.provider.clone();
            self.prog_job = Some((key, env.data.programme_job(source, q)));
            return;
        }
        let Some((k, job)) = &mut self.prog_job else {
            return;
        };
        let k = *k;
        match job.poll() {
            Some(ProgrammeOutcome::Found(info)) => {
                self.prog_job = None;
                self.prog_info = Some((k, *info));
            }
            Some(_) => self.prog_job = None,
            None if !job.is_pending() => self.prog_job = None,
            None => {}
        }
    }

    pub fn metadata_wants(&self) -> MetadataWants {
        let mut logos: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for c in self.model.channels().iter().filter(|c| !c.radio) {
            logos
                .entry(c.id.provider.clone())
                .or_default()
                .push(c.name.clone());
        }
        let mut programmes: std::collections::BTreeMap<
            String,
            Vec<tv_core::metadata::programme::ProgrammeQuery>,
        > = Default::default();
        let now = self.model.now();
        for c in self.model.channels().iter().filter(|c| !c.radio) {
            for e in c.events.iter().filter(|e| e.end > now).take(2) {
                programmes
                    .entry(c.id.provider.clone())
                    .or_default()
                    .push(tv_core::metadata::programme::ProgrammeQuery {
                        title: e.title.clone(),
                        description: e.description.clone(),
                        genre: e.genre.clone(),
                        crid_series: e.crid_series.clone(),
                        crid_episode: e.crid_episode.clone(),
                    });
            }
        }
        (logos.into_iter().collect(), programmes.into_iter().collect())
    }

    pub fn set_programme_info_for_test(&mut self, info: tv_core::metadata::programme::ProgrammeInfo) {
        if let Some(p) = &self.panel {
            let key = (p.row, p.event);
            self.prog_asked = Some(key);
            self.prog_info = Some((key, info));
        }
    }

    fn poll_guides(&mut self) {
        let Some(job) = &mut self.guide_job else {
            return;
        };
        match job.poll() {
            Some(list) => {
                self.guide_job = None;
                for (id, progs) in list {
                    self.model.set_events(&id, epg_events(&progs));
                }
                self.sync_grid();
            }
            None if !job.is_pending() => self.guide_job = None,
            None => {}
        }
    }

    fn sync_guide_status(&mut self, env: &Env) {
        let gv = &env.guide_view;
        self.guide_busy = gv.waiting() || gv.active;
        self.guide_line = gv.line(crate::live::local_hm);
        let key = self
            .programmes_row
            .and_then(|r| self.model.channel(r))
            .map(|c| c.id.id.clone())
            .unwrap_or_default();
        self.empty_text = gv.empty_channel_text(&key);
        if gv.generation != self.seen_generation {
            self.seen_generation = gv.generation;
            self.reload_guides = true;
        }
    }

    fn start_guide_batch(&mut self, env: &Env) {
        if self.guide_job.is_some() || self.loading {
            return;
        }
        let r = self.visible_range();
        let page = self.geo.visible;
        let from = r.start.saturating_sub(page);
        let to = r.end + page;
        let ids = if self.reload_guides {
            self.reload_guides = false;
            let mut ids = self.model.row_ids(from, to);
            ids.truncate(BATCH);
            ids
        } else {
            self.model.rows_missing_guide(from, to, BATCH)
        };
        if !ids.is_empty() {
            self.guide_job = Some(env.data.guides_job(ids));
        }
    }

    fn poll_refresh(&mut self) {
        let Some(job) = &mut self.refresh_job else {
            return;
        };
        match job.poll() {
            Some(Ok(note)) => {
                self.refresh_job = None;
                self.status = if note.is_empty() {
                    "Guide refreshed".to_string()
                } else {
                    note
                };
                self.model.invalidate_guides();
                self.guide_job = None;
            }
            Some(Err(e)) => {
                self.refresh_job = None;
                self.status = e;
            }
            None if !job.is_pending() => self.refresh_job = None,
            None => {}
        }
    }

    fn poll_signal(&mut self, dt: f32, env: &Env) {
        if let Some(j) = &mut self.signal_job {
            match j.poll() {
                Some(r) => {
                    self.signal = r;
                    self.signal_job = None;
                }
                None if !j.is_pending() => self.signal_job = None,
                None => {}
            }
        }
        self.signal_age += dt;
        if self.watching || self.signal_job.is_some() || self.signal_age < 2.0 {
            return;
        }
        if let Some(c) = self.model.focused_channel() {
            self.signal_age = 0.0;
            self.signal_job = Some(env.data.signal_job(c.id.clone()));
        }
    }

    fn maybe_auto_refresh(&mut self, dt: f32, env: &Env) {
        self.idle += dt;
        if self.auto_in > 0.0 {
            self.auto_in -= dt;
        }
        if self.watching
            || self.loading
            || self.refresh_job.is_some()
            || self.auto_in > 0.0
            || self.idle < AUTO_IDLE_SECS
            || self.model.count() == 0
        {
            return;
        }
        self.auto_in = AUTO_EVERY_SECS;
        self.start_refresh(env, "Updating the guide in the background");
    }

    fn follow_focus(&mut self, lay: &Layout) {
        if let Some(rows) = self.held_px.take() {
            self.scroll.snap(rows * self.metrics().pitch());
            self.follow = false;
            self.last_focus_row = self.focus_index();
            return;
        }
        let idx = self.focus_index();
        if self.follow || idx != self.last_focus_row {
            self.last_focus_row = idx;
            self.follow = false;
            let goal = self.scroll_goal(lay);
            if (goal - self.scroll.target()).abs() > 0.5 {
                self.scroll.retarget(goal, 0.14, curve::SCROLL);
            }
        }
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        self.fit(&lay);
        self.follow_focus(&lay);
        crate::panel::paint_backdrop(p, env);
        self.hits.begin();
        self.paint_chips(st, p);
        self.paint_status(p);
        if self.loading {
            ui::message(p, self.geo.x + 36.0, self.geo.area.y + 24.0, "Loading channels", "");
            let a = self.geo.area;
            let top = a.y + 24.0 + 72.0;
            let rows = Rect::new(self.geo.x + 36.0, top, self.geo.w - 72.0, (a.bottom() - top).max(0.0));
            ui::skeleton_column(p, rows, self.geo.row_h, self.geo.gap, st.clock, env.settings.reduced);
        } else if self.model.count() == 0 {
            let hint = if self.model.channel_count() == 0 {
                "Scan for channels in Settings, Live TV"
            } else {
                "No channels in this group"
            };
            ui::message(p, self.geo.x + 36.0, self.geo.area.y + 24.0, "Nothing here yet.", hint);
        } else if self.panel.is_some() {
            self.paint_panel(st, p);
        } else if self.programmes_row.is_some() {
            self.paint_programmes(st, p);
        } else if self.list_mode() {
            self.paint_list(st, p);
        } else {
            self.paint_grid(st, p);
        }
        self.paint_entry(st, p);
    }

    fn paint_chips(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let size = if self.stacked { 20.0 } else { 24.0 };
        let h = (size / 0.55_f32).round().min(lp::CHIP_H);
        let n = self.chip_count();
        let mut rects = Vec::new();
        let mut x = g.x;
        for i in 0..n {
            let w = ui::pill_width(st, &self.chip_label(i), size);
            rects.push(Rect::new(x, g.chips_y, w, h));
            x += w + 10.0;
        }
        let show_focus = self.chips_focus && self.focus_visible;
        let band = Rect::new(g.x - 2.0, g.chips_y - 4.0, g.w + 4.0, h + 8.0);
        let right_edge = g.x + g.w;
        let focus = rects.get(self.chip).copied().unwrap_or(Rect::new(g.x, g.chips_y, 0.0, h));
        let shift = (focus.right() - right_edge).max(0.0);
        self.chip_draws.clear();
        self.chip_band = band;
        p.push_clip(band);
        for (i, r) in rects.iter().enumerate() {
            let r = r.translate(-shift, 0.0);
            let whole = r.x >= g.x - 0.5 && r.right() <= right_edge + 0.5;
            self.chip_draws.push((i, r, whole));
            if !whole {
                continue;
            }
            self.hits.item(r, Some(band), 0, i);
            let on = self.model.groups_present().get(i) == Some(&self.model.group());
            let focused = show_focus && self.chip == i;
            self.paint_chip(st, p, r, &self.chip_label(i), size, on, focused);
        }
        p.pop_clip();
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_chip(
        &self,
        st: &mut Stage,
        p: &mut Painter,
        r: Rect,
        label: &str,
        size: f32,
        on: bool,
        focused: bool,
    ) {
        if focused {
            let lit = ui::keyboard_lit(true);
            p.fill(r, r.h * 0.5, paper(ui::pill_alpha(0.10, true)));
            p.text(
                r.x + size * 0.55,
                r.y + (r.h - size * 1.25) * 0.5,
                label,
                TextStyle::new(size, 700, if lit { ui::INK } else { txt(0.95) })
                    .width(r.w)
                    .lines(1),
            );
            return;
        }
        ui::pill(st, p, r.x, r.y, r.h, label, on);
    }

    fn paint_status(&mut self, p: &mut Painter) {
        let g = self.geo;
        let text = if !self.status.is_empty() {
            self.status.clone()
        } else if self.loading {
            "Loading channels".to_string()
        } else if let Some(row) = self.programmes_row {
            self.model
                .channel(row)
                .map(|c| format!("{} {}", c.number, c.name))
                .unwrap_or_default()
        } else if !self.guide_line.is_empty() {
            format!("{} channels, {}", self.model.count(), self.guide_line)
        } else {
            format!("{} channels", self.model.count())
        };
        let w = if self.list_mode() { g.w } else { g.ch_w };
        p.text(
            g.x + 6.0,
            g.header_y + 6.0,
            &text,
            TextStyle::new(22.0, 500, txt(0.7)).width(w).lines(1),
        );
    }

    fn paint_grid(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let now = self.now;
        lp::paint_time_header(p, &self.model, &g);
        let range = self.visible_range();
        self.frame_rows = range.len();
        let off = self.scroll.value();
        let metrics = self.metrics();
        let area = g.area;
        p.push_clip(area);
        let focus_row = self.model.focus_row();
        let focus_time = self.model.focus_time();
        let focus_on = !self.chips_focus && self.focus_visible;
        for idx in range {
            let rect = metrics.row_rect(area, idx, off);
            let Some(c) = self.model.channel(idx) else {
                continue;
            };
            let row_focus = idx == focus_row;
            let look = RowLook {
                focused: row_focus,
                focus_visible: focus_on,
                now,
                pending: self.guide_busy,
            };
            let chan_rect = Rect::new(g.x, rect.y, g.ch_w, g.row_h);
            lp::paint_channel_cell(p, chan_rect, area, c, &look);
            lp::paint_logo(st, p, lp::logo_rect_grid(chan_rect), c);
            self.hits.item(chan_rect, Some(area), idx + 1, 0);
            for (bi, b) in self.model.blocks(idx).iter().enumerate() {
                let br = lp::block_rect(&self.model, &g, rect.y, b);
                let focused = row_focus
                    && !self.name_focus
                    && focus_time >= b.start
                    && focus_time < b.end;
                lp::paint_block(p, br, area, c, b, &look, focused);
                self.hits.item(br, Some(area), idx + 1, bi + 1);
            }
        }
        p.pop_clip();
        let rows_bottom = metrics
            .row_rect(area, self.model.count().saturating_sub(1), off)
            .bottom();
        lp::paint_now_line(p, &self.model, &g, rows_bottom);
        if let Some(d) = g.detail {
            let channel = self.model.focused_channel();
            let event = self.model.focused_event();
            lp::paint_detail(
                st,
                p,
                d,
                &DetailLook {
                    channel,
                    event,
                    now,
                    signal: self.signal,
                    pending: self.guide_busy,
                },
            );
        }
    }

    fn paint_panel(&mut self, st: &mut Stage, p: &mut Painter) {
        let Some(panel) = self.panel.clone() else {
            return;
        };
        let Some(c) = self.model.channel(panel.row) else {
            return;
        };
        let Some(e) = c.events.get(panel.event) else {
            return;
        };
        let g = self.geo;
        let w = (g.w * 0.6).clamp(420.0, 900.0).min(g.w);
        let h = 360.0;
        let r = Rect::new(g.x + (g.w - w) * 0.5, g.area.y + 20.0, w, h);
        self.hits.item(r, None, 0, 99);
        ui::glass(p, r, 36.0, 0.8);
        let pad = 32.0;
        let info = self
            .prog_info
            .as_ref()
            .filter(|(k, _)| *k == (panel.row, panel.event))
            .map(|(_, i)| i.clone());
        let poster_w = 96.0;
        let has_poster = info.as_ref().is_some_and(|i| i.poster_url.is_some());
        let tw_full = w - pad * 2.0;
        let tw = if has_poster { tw_full - poster_w - 20.0 } else { tw_full };
        if let Some(url) = info.as_ref().and_then(|i| i.poster_url.clone()) {
            let pr = Rect::new(r.right() - pad - poster_w, r.y + 22.0, poster_w, poster_w * 1.5);
            let src = crate::images::ImageSource::Url(url);
            st.tex.want(src.clone(), crate::textures::POSTER_SIZE);
            p.fill(pr, 10.0, txt(0.08));
            if let Some(ready) = st.tex.get(&src, crate::textures::POSTER_SIZE) {
                let uv = crate::ui::cover_uv(ready.size, pr.w / pr.h, (0.5, 0.5));
                p.image(ready.tex, pr, 10.0, uv, tv_core::geom::Color::WHITE.alpha(ready.fade));
            }
        }
        p.text(
            r.x + pad,
            r.y + 22.0,
            &e.title,
            TextStyle::new(34.0, 700, txt(1.0)).width(tw).lines(2),
        );
        p.text(
            r.x + pad,
            r.y + 100.0,
            &format!(
                "{} {}, {} to {}, {}",
                c.number,
                c.name,
                crate::live::local_hm(e.start),
                crate::live::local_hm(e.end),
                crate::live::duration_text(e.end - e.start)
            ),
            TextStyle::new(22.0, 500, txt(0.8)).width(tw).lines(1),
        );
        let desc = if e.description.is_empty() {
            "No description in the guide"
        } else {
            e.description.as_str()
        };
        let tags: Vec<&str> = [e.genre.as_str(), e.rating.as_str()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect();
        let mut y = r.y + 140.0;
        if !tags.is_empty() {
            p.text(
                r.x + pad,
                y,
                &tags.join("   "),
                TextStyle::new(20.0, 700, txt(0.9)).width(tw).lines(1),
            );
            y += 34.0;
        }
        p.text(
            r.x + pad,
            y,
            desc,
            TextStyle::new(21.0, 400, txt(0.75)).width(tw).lines(3).leading(1.2),
        );
        if let Some(i) = &info
            && !i.cast.is_empty()
        {
            let names: Vec<&str> = i.cast.iter().take(4).map(String::as_str).collect();
            p.text(
                r.x + pad,
                y + 82.0,
                &format!("With {}", names.join(", ")),
                TextStyle::new(20.0, 500, txt(0.7)).width(tw_full).lines(1),
            );
        }
        let label = "Play channel now";
        let size = 24.0;
        let bw = ui::pill_width(st, label, size);
        let bh = (size / 0.55_f32).round();
        let b = Rect::new(r.x + pad, r.bottom() - pad - bh, bw, bh);
        self.hits.item(b, None, 0, 98);
        self.paint_chip(st, p, b, label, size, false, self.focus_visible);
    }

    fn paint_list(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let range = self.visible_range();
        self.frame_rows = range.len();
        let off = self.scroll.value();
        let metrics = self.metrics();
        let area = g.area;
        let focus_row = self.model.focus_row();
        let focus_on = !self.chips_focus && self.focus_visible;
        p.push_clip(area);
        for idx in range {
            let rect = metrics.row_rect(area, idx, off);
            let Some(c) = self.model.channel(idx) else {
                continue;
            };
            lp::paint_list_row(
                p,
                rect,
                area,
                &ListRowLook {
                    channel: c,
                    now: self.now,
                    focused: idx == focus_row,
                    focus_visible: focus_on,
                    pending: self.guide_busy,
                },
            );
            self.hits.item(rect, Some(area), idx + 1, 0);
            if let Some(c) = self.model.channel(idx) {
                lp::paint_logo(st, p, lp::logo_rect_list(rect), c);
            }
        }
        p.pop_clip();
    }

    fn paint_programmes(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let events = self.programme_events();
        let range = self.visible_range();
        self.frame_rows = range.len();
        let off = self.scroll.value();
        let metrics = self.metrics();
        let area = g.area;
        p.push_clip(area);
        for idx in range {
            let rect = metrics.row_rect(area, idx, off);
            let Some(e) = events.get(idx) else { continue };
            lp::paint_programme_row(
                p,
                rect,
                area,
                e,
                self.now,
                idx == self.prog_sel,
                self.focus_visible && !self.chips_focus,
            );
            self.hits.item(rect, Some(area), idx + 1, 0);
        }
        p.pop_clip();
        if events.is_empty() {
            let (title, hint) = self.empty_text.clone();
            let (title, hint) = if title.is_empty() {
                ("No guide data for this channel".to_string(), "Refresh the guide to read it from the air".to_string())
            } else {
                (title, hint)
            };
            ui::message(p, g.x + 36.0, area.y + 24.0, &title, &hint);
            let label = if self.refresh_job.is_some() {
                "Reading this channel"
            } else {
                "Read this channel now"
            };
            let lit = self.focus_visible && !self.chips_focus;
            ui::pill(st, p, g.x + 36.0, area.y + 180.0, 52.0, label, lit);
        }
    }

    fn paint_entry(&self, st: &mut Stage, p: &mut Painter) {
        if self.entry.is_empty() {
            return;
        }
        let g = self.geo;
        let style = TextStyle::new(64.0, 800, ui::INK).width(300.0).lines(1);
        let w = st.r.measure_text(&self.entry, &style).width + 80.0;
        let r = Rect::new(g.x + g.w * 0.5 - w * 0.5, g.area.y + 30.0, w, 110.0);
        p.fill(r, 40.0, paper(0.96));
        p.text(r.x + 40.0, r.y + 14.0, &self.entry, style);
    }

    pub fn focused_rect(&self) -> Option<Rect> {
        let (r, c) = self.grid_cell();
        self.hits.rect_of(r, c)
    }

    fn focus_cell(&mut self, row: usize, col: usize) -> bool {
        if row == 0 {
            if col >= self.chip_count() {
                return false;
            }
            self.chips_focus = true;
            self.chip = col;
            self.sync_grid();
            return true;
        }
        let idx = row - 1;
        if self.panel.is_some() {
            self.panel = None;
        }
        if self.programmes_row.is_some() {
            if idx >= self.programme_events().len() {
                return false;
            }
            self.prog_sel = idx;
            return true;
        }
        if idx >= self.model.count() {
            return false;
        }
        self.chips_focus = false;
        self.name_focus = col == 0 && !self.list_mode();
        if col == 0 {
            self.model.jump_to_row(idx);
        } else {
            self.model.focus_block_index(idx, col - 1);
        }
        self.sync_grid();
        true
    }

    pub fn grid_cell(&self) -> (usize, usize) {
        let f = self.grid.focus();
        (f.row, f.col)
    }
}

impl crate::nav::Screen for LiveView {
    fn grid(&self) -> &FocusGrid {
        &self.grid
    }

    fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        LiveView::press(self, key, env)
    }

    fn show_focus(&mut self, on: bool) {
        self.focus_visible = on;
    }
}

impl Pointable for LiveView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, env: &mut Env) -> bool {
        let moved = self.focus_cell(row, col);
        if moved && env.pointer_focus {
            self.last_focus_row = self.focus_index();
            self.follow = false;
        }
        moved
    }

    fn nav(&mut self, n: Nav, _env: &mut Env) -> bool {
        match n {
            Nav::Tab(_) if !self.stacked && !self.loading && self.model.count() > 0 => {
                self.toggle_view();
                true
            }
            Nav::Jump(Jump::PageUp) => {
                self.page(false);
                true
            }
            Nav::Jump(Jump::PageDown) => {
                self.page(true);
                true
            }
            Nav::Jump(Jump::First) | Nav::Jump(Jump::RowStart) => {
                self.chips_focus = false;
                self.model.jump_to_row(0);
                self.prog_sel = 0;
                self.sync_grid();
                true
            }
            Nav::Jump(Jump::Last) | Nav::Jump(Jump::RowEnd) => {
                self.chips_focus = false;
                let last = self.model.count().saturating_sub(1);
                self.model.jump_to_row(last);
                self.prog_sel = self.programme_events().len().saturating_sub(1);
                self.sync_grid();
                true
            }
            _ => false,
        }
    }

    fn key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press(key, env)
    }

    fn scroll(&mut self, _at: (f32, f32), _dx: f32, dy: f32, direct: bool, env: &mut Env) -> bool {
        let max = (self.metrics().content_height() - self.geo.area.h).max(0.0);
        let to = (self.scroll.target() + dy).clamp(0.0, max);
        if (to - self.scroll.target()).abs() < 0.01 {
            return false;
        }
        let dur = if direct || env.settings.reduced { 0.0 } else { 0.12 };
        self.scroll.retarget(to, dur, curve::SCROLL);
        self.last_focus_row = self.focus_index();
        true
    }

    fn type_ahead(&mut self, c: char, env: &mut Env) -> bool {
        if c == 'f' && !self.loading {
            return self.toggle_favourite(env);
        }
        self.type_digit(c)
    }

    fn indicator(&self, env: &Env) -> Option<Indicator> {
        let max = (self.metrics().content_height() - self.geo.area.h).max(0.0);
        if max <= 0.0 {
            return None;
        }
        let total = max + self.geo.area.h;
        Some(Indicator {
            start: (self.scroll.value() / total).clamp(0.0, 1.0),
            size: (self.geo.area.h / total).clamp(0.05, 1.0),
            track: Rect::new(
                env.layout.right() + 20.0,
                self.geo.area.y,
                6.0,
                self.geo.area.h,
            ),
        })
    }
}
