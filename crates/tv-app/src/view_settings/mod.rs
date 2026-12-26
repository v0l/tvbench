mod actions;
mod frame;
mod model;
mod prefs;
mod routes;
mod sources;
#[cfg(test)]
mod stacked_rows;
mod values;

pub use model::{
    deint_quality_from_index, deint_quality_index, mode_from_index, mode_index, quality_from_index,
    quality_index, scale_from_index, scale_index,
};
pub use prefs::*;

#[cfg(feature = "os")]
pub fn standby_follows_tv() -> bool {
    tv_core::cec::standby_follows_tv(
        &crate::config::config_dir(),
        std::path::Path::new(tv_core::cec::STANDBY_BOOT_FILE),
    )
}

use std::collections::HashMap;

use glass_bench_core::Scale;
use glass_bench_core::focus::{FocusGrid, RowSpec};
use glass_bench_core::motion::{Tween, curve, time};
use glass_bench_core::nav::NavStack;
use glass_bench_core::settings::RowKind;
use glass_bench_ui::Look;
use glass_bench_widgets::settings::{Page, SettingsChange, SettingsScreen, category_id};
use glass_bench_widgets::{Id, Ui};
use tv_core::provider::ProviderError;

use crate::app::Env;
use crate::page::{Ambient, PageIo};
use crate::settings_registry::{self as registry, CategoryId, Context};
use glass_bench_core::router::Hits;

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

use crate::view_settings::model::SOURCES_SECTION_TITLE;

pub const SOURCE_BUTTONS: usize = 5;

pub type SourceStateResult = (SourceState, Option<ProviderError>);

pub const COLUMN_BASE: usize = 10_000;

pub(crate) const UNIT: f32 = 1.0;
pub(crate) const TOP: f32 = 150.0;
pub(crate) const BOTTOM: f32 = 48.0;
const SYSTEM_REFRESH_SECS: f32 = 5.0;

#[derive(Clone, Debug)]
pub(crate) struct Card {
    pub row: String,
    pub id: String,
    pub name: String,
    pub state: String,
    pub detail: String,
    pub enabled: bool,
    pub confirming: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Cell {
    pub page_index: usize,
    pub ids: Vec<Id>,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    Setting(SettingsChange),
    Open(Pref),
    Card { id: String, col: usize },
}

pub struct SettingsView {
    ui: Ui,
    nav: NavStack<u32>,
    screen: SettingsScreen,
    queue: Vec<glass_bench_core::input::Event>,
    changes: Vec<Change>,
    look_key: (bool, u32),
    list_span: (f32, f32),
    remembered_focus: Option<Id>,
    grid: FocusGrid,
    cells: Vec<Cell>,
    blurred: bool,
    appear: Tween,
    ctx: Context,
    cats_list: Vec<CategoryId>,
    cat: usize,
    pending_category: Option<usize>,
    last_row_path: Option<String>,
    last_page: (Page, Option<String>),
    memo: HashMap<CategoryId, (usize, usize)>,
    prefs: Vec<(String, Pref)>,
    cards: Vec<Card>,
    pub provider_ids: Vec<String>,
    states: HashMap<String, SourceState>,
    state_jobs: Vec<(String, crate::jobs::Job<SourceStateResult>)>,
    reasons: HashMap<String, Option<ProviderError>>,
    confirm_remove: Option<String>,
    pub system: crate::diag::SystemInfo,
    #[cfg(feature = "os")]
    pub hdmi: Option<crate::hdmi_link::HdmiLink>,
    #[cfg(feature = "os")]
    pub ssh: Option<crate::ssh_info::SshInfo>,
    pub bench: Option<crate::bench::last::LastRun>,
    t: f32,
    system_at: f32,
    query: String,
    typed_at: f32,
    hits: Hits,
    list_rect: glass_bench_core::Rect,
    pitch: f32,
    io: PageIo,
}

fn look_for(env: &impl Ambient, span: (f32, f32)) -> Look {
    look(env.high_contrast(), settings_anchor(env, span))
}

pub(crate) fn settings_span(env: &impl Ambient) -> (f32, f32) {
    (TOP, (env.layout().h - TOP - BOTTOM).max(120.0))
}

pub(crate) fn settings_anchor(env: &impl Ambient, span: (f32, f32)) -> f32 {
    env.layout().anchor_within(span.0, span.1)
}

pub fn look(high_contrast: bool, scroll_anchor: f32) -> Look {
    let mut look = crate::theme::look(high_contrast, glass_bench_render::Quality::High);
    look.theme.spacing.scroll_anchor = scroll_anchor;
    look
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
            tuner: env
                .data
                .registry
                .entries()
                .iter()
                .any(|e| e.kind == "tuner"),
            ..Context::default()
        };
        #[cfg(feature = "os")]
        {
            ctx.os_updates = env.os_updates.available();
            ctx.reboot_required = env.os_updates.reboot_required();
            ctx.display_link = hdmi.is_some();
            ctx.ssh = env.ssh.is_some();
        }
        let cats_list = registry::visible_categories(&ctx);
        let scale = Scale {
            factor: 1.0,
            width_dp: env.layout.col_w() / UNIT,
            height_dp: (env.layout.h - TOP - BOTTOM) / UNIT,
        };
        let screen = model::empty_screen();
        let mut v = SettingsView {
            pitch: screen.pitch(),
            screen,
            ui: Ui::new(look_for(env, settings_span(env)), scale),
            list_span: settings_span(env),
            nav: NavStack::new(0),
            queue: Vec::new(),
            changes: Vec::new(),
            look_key: (
                env.settings.high_contrast,
                settings_anchor(env, settings_span(env)).to_bits(),
            ),
            remembered_focus: None,
            grid: FocusGrid::new(vec![RowSpec::strip(1)]),
            cells: Vec::new(),
            blurred: false,
            appear: Tween::new(0.0),
            ctx,
            cats_list,
            cat: 0,
            pending_category: None,
            last_row_path: None,
            last_page: (Page::Categories, None),
            memo: HashMap::new(),
            prefs: Vec::new(),
            cards: Vec::new(),
            provider_ids,
            states,
            state_jobs,
            reasons: HashMap::new(),
            confirm_remove: None,
            system: crate::diag::SystemInfo::load(),
            #[cfg(feature = "os")]
            hdmi,
            #[cfg(feature = "os")]
            ssh: env.ssh.as_ref().map(crate::ssh_info::SshInfo::load),
            bench: crate::bench::last::LastRun::load(),
            t: 0.0,
            system_at: 0.0,
            query: String::new(),
            typed_at: f32::NEG_INFINITY,
            hits: crate::ui::hits(),
            list_rect: glass_bench_core::Rect::default(),
            io: PageIo::default(),
        };
        v.ui.reduced = env.settings.reduced;
        v.rebuild_model(env);
        v.frame(env, 0.0);
        v.refresh_cells();
        v
    }

    fn rebuild_model(&mut self, env: &Env) {
        let built = self.build_model(env);
        self.cards = self.build_cards(env);
        self.prefs = built.prefs;
        let page = self.screen.page.clone();
        let picker = self.screen.picker.clone();
        self.screen.model = built.model;
        self.screen.page = page;
        self.screen.picker = picker;
    }

    pub fn rows_top(&self) -> f32 {
        let (list, _) = self.nav_list();
        let r = self.ui.responses.get(list).rect;
        self.list_rect.y + r.y * UNIT
    }

    pub fn rows_viewport(&self) -> f32 {
        let (list, _) = self.nav_list();
        self.ui.scroller(list).map_or(0.0, |s| s.viewport()) * UNIT
    }

    pub fn active_grid(&self) -> &FocusGrid {
        &self.grid
    }

    pub fn category_focus(&self) -> glass_bench_core::focus::Focus {
        glass_bench_core::focus::Focus {
            row: self.cat,
            col: 0,
        }
    }

    pub fn focus_is_in_the_other_pane(&self) -> bool {
        if self.screen.picker.is_some() || self.blurred {
            return false;
        }
        let Some(id) = self.ui.focus() else {
            return false;
        };
        let on_a_category = (0..self.cats_list.len()).any(|i| category_id(i) == id);
        match self.level() {
            Level::Rows => on_a_category,
            Level::Column => !on_a_category,
        }
    }

    pub fn inside_a_page(&self) -> bool {
        self.screen.picker.is_some() || (self.level() == Level::Rows && !self.screen.columns)
    }

    pub fn level(&self) -> Level {
        match self.screen.page {
            Page::Categories => Level::Column,
            Page::Path(_) => Level::Rows,
        }
    }

    pub fn scroll_offset(&self) -> f32 {
        self.ui.offset(self.screen.list_id()) * UNIT
    }

    pub fn scroll_max(&self) -> f32 {
        self.ui
            .scroller(self.screen.list_id())
            .map(|s| s.max())
            .unwrap_or(0.0)
            * UNIT
    }

    pub fn scroll_viewport(&self) -> f32 {
        self.ui
            .scroller(self.screen.list_id())
            .map(|s| s.viewport())
            .unwrap_or(0.0)
            * UNIT
    }

    pub fn shown_row_count(&self) -> usize {
        self.screen.row_count()
    }

    pub fn shown_row_labels(&self) -> Vec<(String, bool)> {
        let Page::Path(p) = &self.screen.page else {
            return Vec::new();
        };
        let rows = self.screen.model.page(p).map(|(_, r)| r).unwrap_or(&[]);
        rows.iter()
            .map(|r| {
                let actionable = !matches!(r.kind, RowKind::Heading | RowKind::Info(_));
                (r.label.clone(), actionable)
            })
            .collect()
    }

    pub fn category(&self) -> CategoryId {
        self.cats_list[self.cat.min(self.cats_list.len() - 1)]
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
        if !registry::kind_of(pref)?.focusable() {
            return None;
        }
        let mut n = 0;
        for (title, rows) in registry::visible_sections(cat, &self.ctx) {
            if cat == CategoryId::Sources && title == SOURCES_SECTION_TITLE {
                n += self.provider_ids.len() + 1;
            }
            for p in rows {
                if !registry::kind_of(p).is_some_and(|k| k.focusable()) {
                    continue;
                }
                if p == pref {
                    return Some(n);
                }
                n += 1;
            }
        }
        None
    }

    pub fn context(&self) -> Context {
        self.ctx
    }

    pub fn focused_pref(&self) -> Option<Pref> {
        if self.level() != Level::Rows || self.screen.picker.is_some() {
            return None;
        }
        let path = self.focused_path()?;
        self.pref_for(&path)
    }

    pub fn open(&mut self, reduced: bool) {
        self.appear
            .retarget(1.0, if reduced { 0.0 } else { time::SCREEN }, curve::SCREEN);
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        self.poll_states();
        self.t += dt;
        self.appear.step(dt);
        if self.t - self.system_at > SYSTEM_REFRESH_SECS {
            self.system_at = self.t;
            self.system = crate::diag::SystemInfo::load();
            #[cfg(feature = "os")]
            {
                self.ssh = env.ssh.as_ref().map(crate::ssh_info::SshInfo::load);
            }
        }
        self.sync_values(env);
        self.frame(env, dt);
        self.refresh_cells();
    }
}
