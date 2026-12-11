mod actions;
mod input;
mod paint;
mod prefs;
mod sources;
mod values;

pub use prefs::*;

use std::collections::HashMap;

use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::motion::{Tween, curve, time};

use crate::app::Env;
use crate::pointer::Hits;
use crate::settings_registry::{self as registry, CategoryId, Context};
use crate::ui::{self, FocusAnim};
use glass_bench_ui::ScrollState;
use crate::view_home::Outcome;
use tv_core::provider::ProviderError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceState {
    Checking,
    Connected,
    Unreachable,
    SignedOut,
    Disabled,
}

impl SourceState {
    pub fn label(self) -> &'static str {
        match self {
            SourceState::Checking => "Checking",
            SourceState::Connected => "Connected",
            SourceState::Unreachable => "Unreachable",
            SourceState::SignedOut => "Signed out",
            SourceState::Disabled => "Disabled",
        }
    }
}

pub const SOURCE_BUTTONS: usize = 5;

pub type SourceStateResult = (SourceState, Option<ProviderError>);

pub const COLUMN_BASE: usize = 10_000;
const CONTENT_TOP: f32 = 250.0;
const HELP_H: f32 = 76.0;
const HELP_GAP: f32 = 36.0;
const CAT_TOP: f32 = 170.0;
const CAT_PITCH: f32 = 84.0;
const CAT_H: f32 = 76.0;
const SOURCE_PITCH: f32 = 210.0;
const SOURCE_H: f32 = 190.0;
use crate::settings_rows::ROW_H;

pub struct SettingsView {
    pub grid: FocusGrid,
    cats: FocusGrid,
    pub anim: FocusAnim,
    appear: Tween,
    scroll: ScrollState,
    reveal_focus: bool,
    ctx: Context,
    cats_list: Vec<CategoryId>,
    cat: usize,
    level: Level,
    memo: HashMap<CategoryId, (usize, usize)>,
    rows: Vec<Pref>,
    pub provider_ids: Vec<String>,
    states: HashMap<String, SourceState>,
    state_jobs: Vec<(String, crate::jobs::Job<SourceStateResult>)>,
    reasons: HashMap<String, Option<ProviderError>>,
    confirm_remove: Option<String>,
    pub system: crate::diag::SystemInfo,
    #[cfg(feature = "os")]
    pub hdmi: Option<crate::hdmi_link::HdmiLink>,
    pub bench: Option<crate::bench::last::LastRun>,
    t: f32,
    query: String,
    typed_at: f32,
    hits: Hits,
}

impl SettingsView {
    pub fn new(env: &Env) -> SettingsView {
        let provider_ids: Vec<String> = env
            .data
            .registry
            .configured()
            .iter()
            .map(|e| e.id.clone())
            .collect();
        let mut states = HashMap::new();
        let mut state_jobs = Vec::new();
        for e in env.data.registry.configured() {
            if e.enabled {
                states.insert(e.id.clone(), SourceState::Checking);
                state_jobs.push((e.id.clone(), env.data.source_state_job(e.id.clone())));
            } else {
                states.insert(e.id.clone(), SourceState::Disabled);
            }
        }
        #[cfg(feature = "os")]
        let hdmi = crate::hdmi_link::HdmiLink::load();
        #[cfg_attr(not(feature = "os"), allow(unused_mut))]
        let mut ctx = Context {
            remote: env.remote.is_some(),
            tuner: env.data.registry.entries().iter().any(|e| e.kind == "tuner"),
            ..Context::default()
        };
        #[cfg(feature = "os")]
        {
            ctx.os_updates = env.os_updates.available();
            ctx.reboot_required = env.os_updates.reboot_required();
            ctx.display_link = hdmi.is_some();
        }
        let cats_list = registry::visible_categories(&ctx);
        let cats = FocusGrid::new(cats_list.iter().map(|_| RowSpec::strip(1)).collect());
        let mut anim = FocusAnim::new();
        anim.sync(&cats, true);
        let mut v = SettingsView {
            grid: FocusGrid::new(vec![RowSpec::strip(1)]),
            cats,
            anim,
            appear: Tween::new(0.0),
            scroll: ScrollState::new(&ui::skin().theme).with_timed_glide(ui::wheel_glide()),
            reveal_focus: false,
            ctx,
            cats_list,
            cat: 0,
            level: Level::Column,
            memo: HashMap::new(),
            rows: Vec::new(),
            provider_ids,
            states,
            state_jobs,
            reasons: HashMap::new(),
            confirm_remove: None,
            system: crate::diag::SystemInfo::load(),
            #[cfg(feature = "os")]
            hdmi,
            bench: crate::bench::last::LastRun::load(),
            t: 0.0,
            query: String::new(),
            typed_at: f32::NEG_INFINITY,
            hits: Hits::default(),
        };
        v.rebuild();
        v
    }

    pub fn active_grid(&self) -> &FocusGrid {
        match self.level {
            Level::Column => &self.cats,
            Level::Rows => &self.grid,
        }
    }

    pub fn category_focus(&self) -> tv_core::focus::Focus {
        self.cats.focus()
    }

    pub fn level(&self) -> Level {
        self.level
    }

    pub fn scroll_offset(&self) -> f32 {
        self.scroll.offset()
    }

    pub fn category(&self) -> CategoryId {
        self.cats_list[self.cat]
    }

    pub fn categories(&self) -> &[CategoryId] {
        &self.cats_list
    }

    #[cfg(feature = "os")]
    pub fn shows_restart(&self) -> bool {
        self.ctx.os_updates && self.ctx.reboot_required
    }

    pub fn visible_prefs(&self) -> Vec<Pref> {
        self.cats_list
            .iter()
            .flat_map(|c| registry::visible_rows(*c, &self.ctx))
            .collect()
    }

    pub fn row_of(&self, pref: Pref) -> Option<usize> {
        let cat = registry::category_of(pref)?;
        let lead = self.lead_rows_of(cat);
        registry::visible_rows(cat, &self.ctx)
            .iter()
            .position(|p| *p == pref)
            .map(|i| i + lead)
    }

    fn lead_rows_of(&self, cat: CategoryId) -> usize {
        if cat == CategoryId::Sources {
            self.provider_ids.len() + 1
        } else {
            0
        }
    }

    fn lead_rows(&self) -> usize {
        self.lead_rows_of(self.category())
    }

    pub fn focused_pref(&self) -> Option<Pref> {
        self.current_pref()
    }

    pub fn goto(&mut self, pref: Pref, env: &mut Env) -> bool {        let Some(cat) = registry::category_of(pref) else {
            return false;
        };
        let Some(i) = self.cats_list.iter().position(|c| *c == cat) else {
            return false;
        };
        let Some(row) = self.row_of(pref) else {
            return false;
        };
        self.select_category(i, env);
        self.cats.set_focus(i, 0);
        self.grid.set_focus(row, 0);
        self.level = Level::Rows;
        self.remember();
        self.anim.moved_to(self.grid.focus());
        let g = self.grid.clone();
        self.anim.sync(&g, true);
        self.reveal_focus = true;
        true
    }

    pub fn carry_over(&mut self, old: &SettingsView) {
        self.memo = old
            .memo
            .iter()
            .map(|(k, v)| (*k, (v.0, if *k == CategoryId::Sources { 0 } else { v.1 })))
            .collect();
        let cat = old.category();
        if let Some(i) = self.cats_list.iter().position(|c| *c == cat) {
            self.cat = i;
            self.cats.set_focus(i, 0);
            self.rebuild();
        }
        self.level = old.level;
        let g = self.active_grid().clone();
        self.anim.sync(&g, true);
    }

    pub fn focus_cell(&mut self, row: usize, _col: usize) {
        if row < self.cats_list.len() {
            self.cat = row;
            self.cats.set_focus(row, 0);
            self.rebuild();
            self.level = Level::Column;
            let g = self.cats.clone();
            self.anim.sync(&g, true);
        }
    }

    pub fn open(&mut self, reduced: bool) {
        self.appear
            .retarget(1.0, if reduced { 0.0 } else { time::SCREEN }, curve::SCREEN);
    }

    fn remember(&mut self) {
        let f = self.grid.focus();
        self.memo.insert(self.category(), (f.row, f.col));
    }

    fn rebuild(&mut self) {
        let id = self.category();
        let mut specs = Vec::new();
        if id == CategoryId::Sources {
            for _ in &self.provider_ids {
                specs.push(RowSpec::strip(SOURCE_BUTTONS));
            }
            specs.push(RowSpec::strip(1));
        }
        self.rows = registry::visible_rows(id, &self.ctx);
        for _ in &self.rows {
            specs.push(RowSpec::strip(1));
        }
        self.grid = FocusGrid::new(specs);
        let (r, c) = self.memo.get(&id).copied().unwrap_or((0, 0));
        self.grid.set_focus(r, c);
        self.scroll = ScrollState::new(&ui::skin().theme).with_timed_glide(ui::wheel_glide());
        self.reveal_focus = true;
    }

    fn select_category(&mut self, i: usize, env: &mut Env) {
        if i == self.cat {
            return;
        }
        self.cat = i;
        self.rebuild();
        if self.category() == CategoryId::Sound {
            env.audio.refresh_server();
        }
    }

    fn current_pref(&self) -> Option<Pref> {
        if self.level != Level::Rows {
            return None;
        }
        self.grid
            .focus()
            .row
            .checked_sub(self.lead_rows())
            .and_then(|i| self.rows.get(i).copied())
    }

    fn leave_rows(&mut self) {
        self.level = Level::Column;
        self.cats.set_focus(self.cat, 0);
        self.anim.moved_to(self.cats.focus());
        let g = self.cats.clone();
        self.anim.sync(&g, false);
    }

    pub fn enter_rows_now(&mut self) {
        self.enter_rows();
    }

    fn enter_rows(&mut self) -> Outcome {
        if self.grid.row_count() == 0 {
            return Outcome::None;
        }
        self.level = Level::Rows;
        self.anim.moved_to(self.grid.focus());
        let g = self.grid.clone();
        self.anim.sync(&g, false);
        self.reveal_focus = true;
        Outcome::None
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        match self.level {
            Level::Column => self.press_column(key, env),
            Level::Rows => self.press_rows(key, env),
        }
    }

    fn press_column(&mut self, key: Key, env: &mut Env) -> Outcome {
        let before = self.cats.focus();
        match self.cats.press(key) {
            Action::Moved => {
                let f = self.cats.focus();
                if f != before {
                    self.select_category(f.row, env);
                    self.anim.moved_to(f);
                    let g = self.cats.clone();
                    self.anim.sync(&g, false);
                }
                Outcome::None
            }
            Action::Back => Outcome::Back,
            Action::Blocked(Key::Up) => Outcome::FocusMenu,
            Action::Select => self.enter_rows(),
            _ if key == Key::Right => self.enter_rows(),
            _ => Outcome::None,
        }
    }

    fn press_rows(&mut self, key: Key, env: &mut Env) -> Outcome {
        let before = self.grid.focus();
        match self.grid.press(key) {
            Action::Moved => {
                let f = self.grid.focus();
                if f != before {
                    self.remember();
                    self.anim.moved_to(f);
                    let g = self.grid.clone();
                    self.anim.sync(&g, false);
                    self.reveal_focus = true;
                }
                Outcome::None
            }
            Action::Back => {
                self.leave_rows();
                Outcome::None
            }
            Action::Blocked(Key::Up) => Outcome::FocusMenu,
            Action::Select => self.select(env),
            _ if matches!(key, Key::Left | Key::Right) => self.nudge(key, env),
            _ => Outcome::None,
        }
    }

    fn span(&self, row: usize) -> (f32, f32) {
        let lead = self.lead_rows();
        let cards = if lead > 0 {
            self.provider_ids.len() as f32 * SOURCE_PITCH + crate::settings_rows::ROW_PITCH
        } else {
            0.0
        };
        if row < lead {
            let n = self.provider_ids.len();
            if row < n {
                (row as f32 * SOURCE_PITCH, SOURCE_H)
            } else {
                (n as f32 * SOURCE_PITCH, ROW_H)
            }
        } else {
            (cards + crate::settings_rows::row_top(row - lead), ROW_H)
        }
    }

    fn content_height(&self) -> f32 {
        let last = self.grid.row_count().saturating_sub(1);
        let (top, h) = self.span(last);
        top + h + 24.0
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        self.poll_states();
        self.t += dt;
        self.anim.step(dt, env.settings.reduced);
        self.appear.step(dt);
        self.scroll.step(dt);
    }

    fn glide_to(&mut self, to: f32, at_once: bool) {
        if at_once {
            self.scroll.scroll_by(to - self.scroll.offset());
        } else {
            self.scroll.scroll_to(to);
        }
    }
}
