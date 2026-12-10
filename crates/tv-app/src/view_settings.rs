use std::collections::HashMap;

use glass_bench_render::{Painter, Quality, TextAlign, TextStyle};
use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::{Color, Rect};
use tv_core::motion::{Tween, curve, time};

use crate::app::Env;
use crate::pointer::{Hits, Pointable};
use crate::settings_registry::{self as registry, CategoryId, Context};
use crate::stage::Stage;
use crate::ui::{self, FocusAnim, INK, paper};
use glass_bench_ui::ScrollState;
use crate::view_home::{Outcome, SourceCmd};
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
const ROW_PITCH: f32 = 98.0;
const ROW_H: f32 = 86.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pref {
    Quality,
    RenderScale,
    ReducedMotion,
    HighContrast,
    Screensaver,
    Overscan,
    Subtitle(crate::subtitle_prefs::Row),
    Audio(crate::audio_control::Row),
    KeyHints,
    Remote,
    Updates,
    Network,
    Metadata,
    LiveTv,
    TunerStatus,
    TunerScan,
    GuideBackground,
    GuideQuiet,
    GuideIdle,
    OsCheck,
    OsInstall,
    OsRestart,
    OsSecurity,
    OsResult,
    System,
    Benchmark,
    ClearCache,
    CecWake,
    CecActive,
    Display,
    HdrOutput,
    Deinterlace,
    DeinterlaceQuality,
}

impl Pref {
    pub fn all() -> Vec<Pref> {
        let mut v = vec![
            Pref::Quality,
            Pref::RenderScale,
            Pref::ReducedMotion,
            Pref::HighContrast,
            Pref::Screensaver,
            Pref::Overscan,
            Pref::KeyHints,
            Pref::Remote,
            Pref::Updates,
            Pref::Network,
            Pref::Metadata,
            Pref::LiveTv,
            Pref::TunerStatus,
            Pref::TunerScan,
            Pref::GuideBackground,
            Pref::GuideQuiet,
            Pref::GuideIdle,
            Pref::OsCheck,
            Pref::OsInstall,
            Pref::OsRestart,
            Pref::OsSecurity,
            Pref::OsResult,
            Pref::System,
            Pref::Benchmark,
            Pref::ClearCache,
            Pref::CecWake,
            Pref::CecActive,
            Pref::Display,
            Pref::HdrOutput,
            Pref::Deinterlace,
            Pref::DeinterlaceQuality,
        ];
        v.extend(crate::subtitle_prefs::ROWS.iter().map(|r| Pref::Subtitle(*r)));
        v.extend(crate::audio_control::ROWS.iter().map(|r| Pref::Audio(*r)));
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Column,
    Rows,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub reduced: bool,
    pub high_contrast: bool,
    pub quality: Option<Quality>,
    pub render_scale: Option<f32>,
    pub overscan: u32,
    pub screensaver: usize,
    pub subtitles: crate::subtitle_prefs::SubtitlePrefs,
    pub key_hints: bool,
    pub hdr_output: bool,
    pub deinterlace: tv_core::deinterlace::Settings,
    pub scroll_anchor: f32,
    pub live: crate::live_prefs::LivePrefs,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            reduced: false,
            high_contrast: false,
            quality: None,
            render_scale: None,
            overscan: 0,
            screensaver: 0,
            subtitles: crate::subtitle_prefs::SubtitlePrefs::default(),
            key_hints: true,
            hdr_output: true,
            deinterlace: tv_core::deinterlace::Settings::default(),
            scroll_anchor: tv_core::scroll::ANCHOR,
            live: crate::live_prefs::LivePrefs::default(),
        }
    }
}

pub fn cycle_mode(m: tv_core::deinterlace::Mode) -> tv_core::deinterlace::Mode {
    use tv_core::deinterlace::Mode;
    match m {
        Mode::Off => Mode::Auto,
        Mode::Auto => Mode::Always,
        Mode::Always => Mode::Off,
    }
}

pub fn cycle_quality(q: tv_core::deinterlace::Quality) -> tv_core::deinterlace::Quality {
    use tv_core::deinterlace::Quality;
    match q {
        Quality::Automatic => Quality::MotionAdaptive,
        Quality::MotionAdaptive => Quality::Bob,
        Quality::Bob => Quality::Automatic,
    }
}

pub fn idle_choices() -> [u32; 5] {
    [0, 60, 300, 900, 1800]
}

pub fn idle_seconds(choice: usize) -> f32 {
    idle_choices()[choice.min(4)] as f32
}

pub fn idle_label(choice: usize) -> String {
    match idle_choices()[choice.min(4)] {
        0 => "Never".to_string(),
        s if s < 3600 => format!("After {} min", s / 60),
        s => format!("After {} h", s / 3600),
    }
}

pub fn quality_label(q: Option<Quality>) -> &'static str {
    match q {
        None => "Auto",
        Some(Quality::Low) => "Low",
        Some(Quality::Medium) => "Medium",
        Some(Quality::High) => "High",
    }
}

pub fn quality_key(q: Option<Quality>) -> &'static str {
    match q {
        None => "auto",
        Some(Quality::Low) => "low",
        Some(Quality::Medium) => "medium",
        Some(Quality::High) => "high",
    }
}

pub fn quality_from_key(key: &str) -> Option<Quality> {
    match key {
        "low" => Some(Quality::Low),
        "medium" => Some(Quality::Medium),
        "high" => Some(Quality::High),
        _ => None,
    }
}

pub fn render_scale_label(s: Option<f32>) -> &'static str {
    match s {
        None => "Auto",
        Some(v) if v >= 1.0 => "100 percent",
        Some(v) if v >= 0.75 => "75 percent",
        Some(_) => "50 percent",
    }
}

pub fn next_render_scale(s: Option<f32>) -> Option<f32> {
    match s {
        None => Some(1.0),
        Some(v) if v >= 1.0 => Some(0.75),
        Some(v) if v >= 0.75 => Some(0.5),
        Some(_) => None,
    }
}

pub fn next_quality(q: Option<Quality>) -> Option<Quality> {
    match q {
        None => Some(Quality::Low),
        Some(Quality::Low) => Some(Quality::Medium),
        Some(Quality::Medium) => Some(Quality::High),
        Some(Quality::High) => None,
    }
}

impl crate::nav::Screen for SettingsView {
    fn grid(&self) -> &FocusGrid {
        self.active_grid()
    }

    fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        SettingsView::press(self, key, env)
    }

    fn show_focus(&mut self, on: bool) {
        if on {
            let g = self.active_grid().clone();
            self.anim.sync(&g, false);
        } else {
            let g = self.active_grid().clone();
            self.anim.blur(&g);
        }
    }
}

impl Pointable for SettingsView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, env: &mut Env) -> bool {
        if row >= COLUMN_BASE {
            let i = row - COLUMN_BASE;
            if i >= self.cats_list.len() {
                return false;
            }
            let changed = self.level != Level::Column || self.cat != i;
            self.select_category(i, env);
            self.level = Level::Column;
            self.cats.set_focus(i, 0);
            self.anim.moved_to(self.cats.focus());
            let g = self.cats.clone();
            self.anim.sync(&g, false);
            return changed;
        }
        let before = (self.level, self.grid.focus());
        if !self.grid.focus_at(row, col) && self.grid.focus().row != row {
            return false;
        }
        self.level = Level::Rows;
        self.remember();
        self.anim.moved_to(self.grid.focus());
        let g = self.grid.clone();
        self.anim.sync(&g, false);
        before != (self.level, self.grid.focus())
    }

    fn nav(&mut self, n: tv_core::focus::Nav, _env: &mut Env) -> bool {
        let level = self.level;
        let before = self.active_grid().focus();
        let moved = match level {
            Level::Column => self.cats.navigate(n),
            Level::Rows => self.grid.navigate(n),
        };
        if moved && self.active_grid().focus() != before {
            if level == Level::Column {
                self.cat = self.cats.focus().row;
                self.rebuild();
            } else {
                self.remember();
            }
            let f = self.active_grid().focus();
            self.anim.moved_to(f);
            let g = self.active_grid().clone();
            self.anim.sync(&g, false);
            self.reveal_focus = true;
        }
        moved
    }

    fn key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press(key, env)
    }

    fn scroll(&mut self, _at: (f32, f32), _dx: f32, dy: f32, direct: bool, env: &mut Env) -> bool {
        let before = self.scroll.target();
        let to = (before + dy).clamp(0.0, self.scroll.max_offset());
        if to == before {
            return false;
        }
        self.glide_to(to, direct || env.settings.reduced);
        true
    }

    fn indicator(&self, env: &Env) -> Option<crate::pointer::Indicator> {
        if self.scroll.max_offset() <= 0.0 {
            return None;
        }
        let view = env.layout.h - CONTENT_TOP - HELP_H - HELP_GAP;
        let total = self.scroll.max_offset() + view;
        Some(crate::pointer::Indicator {
            start: (self.scroll.offset() / total).clamp(0.0, 1.0),
            size: (view / total).clamp(0.05, 1.0),
            track: Rect::new(env.layout.right() + 56.0, CONTENT_TOP, 6.0, view - 40.0),
        })
    }
}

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
    pub hdmi: Option<crate::hdmi_link::HdmiLink>,
    pub bench: Option<crate::bench::last::LastRun>,
    t: f32,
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
        let hdmi = crate::hdmi_link::HdmiLink::load();
        let ctx = Context {
            remote: env.remote.is_some(),
            tuner: env.data.registry.entries().iter().any(|e| e.kind == "tuner"),
            os_updates: env.os_updates.available(),
            reboot_required: env.os_updates.reboot_required(),
            display_link: hdmi.is_some(),
        };
        let cats_list = registry::visible_categories(&ctx);
        let cats = FocusGrid::new(cats_list.iter().map(|_| RowSpec::strip(1)).collect());
        let mut anim = FocusAnim::new();
        anim.sync(&cats, true);
        let mut v = SettingsView {
            grid: FocusGrid::new(vec![RowSpec::strip(1)]),
            cats,
            anim,
            appear: Tween::new(0.0),
            scroll: ScrollState::new(&ui::skin().theme),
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
            hdmi,
            bench: crate::bench::last::LastRun::load(),
            t: 0.0,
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
        registry::visible_rows(cat, &self.ctx)
            .iter()
            .position(|p| *p == pref)
    }

    pub fn goto(&mut self, pref: Pref, env: &mut Env) -> bool {
        let Some(cat) = registry::category_of(pref) else {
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
            self.rows.clear();
            for _ in &self.provider_ids {
                specs.push(RowSpec::strip(SOURCE_BUTTONS));
            }
            specs.push(RowSpec::strip(1));
        } else {
            self.rows = registry::visible_rows(id, &self.ctx);
            for _ in &self.rows {
                specs.push(RowSpec::strip(1));
            }
        }
        self.grid = FocusGrid::new(specs);
        let (r, c) = self.memo.get(&id).copied().unwrap_or((0, 0));
        self.grid.set_focus(r, c);
        self.scroll = ScrollState::new(&ui::skin().theme);
        self.reveal_focus = true;
    }

    fn select_category(&mut self, i: usize, env: &mut Env) {
        if i == self.cat {
            return;
        }
        self.cat = i;
        self.rebuild();
        if self.category() == CategoryId::Audio {
            env.audio.refresh_server();
        }
    }

    fn current_pref(&self) -> Option<Pref> {
        if self.level != Level::Rows {
            return None;
        }
        self.rows.get(self.grid.focus().row).copied()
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

    fn nudge(&mut self, key: Key, env: &mut Env) -> Outcome {
        let dir = if key == Key::Left { -1 } else { 1 };
        match self.current_pref() {
            Some(Pref::Subtitle(row)) => {
                env.settings.subtitles.adjust(row, dir);
                Outcome::SubtitlesChanged
            }
            Some(Pref::Audio(row)) => {
                if env.audio.adjust(row, dir) {
                    Outcome::AudioChanged
                } else {
                    Outcome::None
                }
            }
            _ => Outcome::None,
        }
    }

    fn select(&mut self, env: &mut Env) -> Outcome {
        let f = self.grid.focus();
        if self.category() == CategoryId::Sources {
            return self.select_source(f);
        }
        let Some(pref) = self.rows.get(f.row).copied() else {
            return Outcome::None;
        };
        match pref {
            Pref::Quality => env.settings.quality = next_quality(env.settings.quality),
            Pref::RenderScale => {
                env.settings.render_scale = next_render_scale(env.settings.render_scale)
            }
            Pref::ReducedMotion => env.settings.reduced = !env.settings.reduced,
            Pref::HighContrast => env.settings.high_contrast = !env.settings.high_contrast,
            Pref::Screensaver => {
                env.settings.screensaver = (env.settings.screensaver + 1) % idle_choices().len()
            }
            Pref::Overscan => env.settings.overscan = (env.settings.overscan + 1) % 6,
            Pref::Subtitle(row) => {
                env.settings.subtitles.adjust(row, 1);
                return Outcome::SubtitlesChanged;
            }
            Pref::Audio(row) => {
                return match row {
                    crate::audio_control::Row::TestSound => {
                        env.audio.test_sound();
                        Outcome::Toast("Playing a tone".into())
                    }
                    crate::audio_control::Row::Receiver => {
                        env.audio.refresh_server();
                        env.audio.refresh();
                        Outcome::Toast("Audio outputs refreshed".into())
                    }
                    crate::audio_control::Row::Passthrough => Outcome::Toast(
                        "Passthrough needs a later update, audio plays as PCM".into(),
                    ),
                    _ => {
                        env.audio.cycle(row);
                        Outcome::AudioChanged
                    }
                };
            }
            Pref::KeyHints => env.settings.key_hints = !env.settings.key_hints,
            Pref::HdrOutput => env.settings.hdr_output = !env.settings.hdr_output,
            Pref::Deinterlace => {
                env.settings.deinterlace.mode = cycle_mode(env.settings.deinterlace.mode);
                return Outcome::DeinterlaceChanged;
            }
            Pref::DeinterlaceQuality => {
                env.settings.deinterlace.quality = cycle_quality(env.settings.deinterlace.quality);
                return Outcome::DeinterlaceChanged;
            }
            Pref::Benchmark => {
                self.bench = crate::bench::last::LastRun::load();
                return Outcome::Toast("Benchmark details refreshed".into());
            }
            Pref::ClearCache => {
                return match tv_core::store::clear_cache(&crate::config::config_dir()) {
                    Ok(()) => Outcome::Toast("Cache cleared, settings and sources kept".into()),
                    Err(e) => Outcome::Toast(format!("Cannot clear the cache: {e}")),
                };
            }
            Pref::Display => {
                self.hdmi = crate::hdmi_link::HdmiLink::load();
                return Outcome::Toast("Display link refreshed".into());
            }
            Pref::Network => return Outcome::OpenNetwork,
            Pref::Metadata => return Outcome::OpenMetadata,
            Pref::LiveTv => return Outcome::OpenChannels,
            Pref::TunerStatus => return Outcome::OpenTuner,
            Pref::TunerScan => return Outcome::OpenScan,
            Pref::GuideBackground => {
                env.settings.live.guide_background = !env.settings.live.guide_background;
                return Outcome::LiveChanged;
            }
            Pref::GuideQuiet => {
                env.settings.live.cycle_quiet();
                return Outcome::LiveChanged;
            }
            Pref::GuideIdle => {
                env.settings.live.only_idle = !env.settings.live.only_idle;
                return Outcome::LiveChanged;
            }
            Pref::Updates => {
                if env.updates.is_webos() {
                    return match env.updates.press() {
                        Ok(m) | Err(m) => Outcome::Toast(m),
                    };
                }
                if env.updates.start() {
                    return Outcome::Toast("Checking for updates".into());
                }
                return Outcome::Toast("No update address is set".into());
            }
            Pref::OsCheck => {
                env.os_updates.cancel_confirm();
                return match env.os_updates.check() {
                    Ok(()) => Outcome::Toast("Checking for updates".into()),
                    Err(e) => Outcome::Toast(e),
                };
            }
            Pref::OsInstall => {
                return match env.os_updates.press_install() {
                    Ok(crate::os_updates::InstallStep::NothingToInstall) => {
                        Outcome::Toast("Nothing to install, check for updates first".into())
                    }
                    Ok(crate::os_updates::InstallStep::Confirm) => {
                        Outcome::Toast("Press OK again to install the listed updates".into())
                    }
                    Ok(crate::os_updates::InstallStep::Started) => {
                        Outcome::Toast("Installing updates".into())
                    }
                    Err(e) => Outcome::Toast(e),
                };
            }
            Pref::OsRestart => {
                return match env.os_updates.restart() {
                    Ok(()) => Outcome::Toast("Restarting".into()),
                    Err(e) => Outcome::Toast(e),
                };
            }
            Pref::OsSecurity => {
                return match env.os_updates.toggle_security() {
                    Ok(true) => Outcome::Toast("Turning on automatic security updates".into()),
                    Ok(false) => Outcome::Toast("Turning off automatic security updates".into()),
                    Err(e) => Outcome::Toast(e),
                };
            }
            Pref::OsResult => {
                env.os_updates.refresh();
                return Outcome::Toast("Update result refreshed".into());
            }
            Pref::System => {
                self.system = crate::diag::SystemInfo::load();
                return Outcome::Toast("System details refreshed".into());
            }
            Pref::CecWake => {
                return if env.cec.wake() {
                    Outcome::Toast("Wake sent to the TV".into())
                } else {
                    Outcome::Toast("CEC service not running".into())
                };
            }
            Pref::CecActive => {
                return if env.cec.make_active() {
                    env.cec.dump();
                    Outcome::Toast("Claimed the HDMI input".into())
                } else {
                    Outcome::Toast("CEC service not running".into())
                };
            }
            Pref::Remote => {
                if let Some(r) = &env.remote {
                    r.service.forget_all();
                    return Outcome::Toast("Paired phones forgotten".into());
                }
            }
        }
        Outcome::None
    }

    fn select_source(&mut self, f: tv_core::focus::Focus) -> Outcome {
        let count = self.provider_ids.len();
        if f.row == count {
            return Outcome::Sources(SourceCmd::Add);
        }
        let Some(id) = self.provider_ids.get(f.row).cloned() else {
            return Outcome::None;
        };
        if self.confirm_remove.as_deref() == Some(id.as_str()) && f.col == 4 {
            self.confirm_remove = None;
            return Outcome::Sources(SourceCmd::Remove(id));
        }
        self.confirm_remove = None;
        match f.col {
            0 => Outcome::Sources(SourceCmd::Edit { id, test: false }),
            1 => Outcome::Sources(SourceCmd::Edit { id, test: true }),
            2 => Outcome::Sources(SourceCmd::Toggle(id)),
            3 => Outcome::Sources(SourceCmd::Up(id)),
            _ => {
                self.confirm_remove = Some(id.clone());
                Outcome::Toast(format!("Press again to remove {id}"))
            }
        }
    }

    pub fn poll_states(&mut self) {
        let mut done = Vec::new();
        for (i, (id, job)) in self.state_jobs.iter_mut().enumerate() {
            match job.poll() {
                Some((s, e)) => {
                    self.states.insert(id.clone(), s);
                    self.reasons.insert(id.clone(), e);
                    done.push(i);
                }
                None if !job.is_pending() => {
                    self.states.insert(id.clone(), SourceState::Unreachable);
                    self.reasons.insert(id.clone(), None);
                    done.push(i);
                }
                None => {}
            }
        }
        for i in done.into_iter().rev() {
            self.state_jobs.remove(i);
        }
    }

    pub fn recheck_failed(&mut self, env: &Env) {
        for id in self.provider_ids.clone() {
            let failed = self.states.get(&id) == Some(&SourceState::Unreachable);
            if failed && !self.state_jobs.iter().any(|(j, _)| *j == id) {
                self.states.insert(id.clone(), SourceState::Checking);
                self.state_jobs
                    .push((id.clone(), env.data.source_state_job(id)));
            }
        }
    }

    pub fn reason_of(&self, id: &str, env: &Env) -> Option<String> {
        if self.states.get(id) != Some(&SourceState::Unreachable) {
            return None;
        }
        let err = self
            .reasons
            .get(id)
            .cloned()
            .flatten()
            .unwrap_or(ProviderError::Offline);
        let host = env.data.registry.host_of_id(id);
        Some(tv_core::network::failure_text(
            env.network,
            &err,
            host.as_deref(),
        ))
    }

    pub fn state_of(&self, id: &str) -> Option<SourceState> {
        self.states.get(id).copied()
    }

    fn span(&self, row: usize) -> (f32, f32) {
        if self.category() == CategoryId::Sources {
            let n = self.provider_ids.len();
            if row < n {
                (row as f32 * SOURCE_PITCH, SOURCE_H)
            } else {
                (n as f32 * SOURCE_PITCH, ROW_H)
            }
        } else {
            (row as f32 * ROW_PITCH, ROW_H)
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

    pub fn summary_of(&self, id: CategoryId, env: &Env) -> String {
        match id {
            CategoryId::Sources => match self.provider_ids.len() {
                0 => "None added yet".to_string(),
                1 => "1 source".to_string(),
                n => format!("{n} sources"),
            },
            CategoryId::Video => format!(
                "Quality {}, HDR {}",
                quality_label(env.settings.quality).to_lowercase(),
                if env.settings.hdr_output { "auto" } else { "off" }
            ),
            CategoryId::Audio => env.audio.summary(),
            CategoryId::Subtitles => format!(
                "{} px, plate {}",
                env.settings.subtitles.size() as u32,
                if env.settings.subtitles.plate { "on" } else { "off" }
            ),
            CategoryId::Playback => format!(
                "Deinterlacing {}",
                env.settings.deinterlace.mode.label().to_lowercase()
            ),
            CategoryId::LiveTv => "Tuners and channels".to_string(),
            CategoryId::Network => {
                if env.network.is_up() {
                    "Connected".to_string()
                } else {
                    "No network".to_string()
                }
            }
            CategoryId::Metadata => {
                match crate::data::metadata_enricher(&crate::config::config_dir()) {
                    Some(m) => {
                        let on = env
                            .data
                            .registry
                            .entries()
                            .iter()
                            .filter(|e| m.mode(&e.id) != tv_core::metadata::Mode::Off)
                            .count();
                        if on == 0 {
                            "Off".to_string()
                        } else {
                            format!("On for {on}")
                        }
                    }
                    None => "Off".to_string(),
                }
            }
            CategoryId::Remote => match &env.remote {
                Some(r) => format!("Phone code {}", r.service.code()),
                None => "TV remote and key hints".to_string(),
            },
            CategoryId::Updates => env.updates.value_label(),
            CategoryId::System => format!("Up {}", self.system.uptime_label()),
        }
    }

    fn data(&self, pref: Pref, env: &Env) -> (String, String, String) {
        let s = String::from;
        match pref {
            Pref::Benchmark => {
                let (v, h) = match &self.bench {
                    Some(b) => (b.headline.clone(), b.path.clone()),
                    None => (
                        "No run yet".to_string(),
                        "Run tvbench --bench over ssh, see docs/benchmark.md".to_string(),
                    ),
                };
                (s("Benchmark"), v, h)
            }
            Pref::ClearCache => (
                s("Clear cache"),
                s("Select to clear"),
                s("Empties the channel books, guide and artwork index. Sources, settings and passwords are kept"),
            ),
            Pref::System => {
                let base = format!("{}. {}", self.system.hint(), env.ladder.diag());
                let hint = match &self.hdmi {
                    Some(l) => format!("{base}. link {}", l.summary()),
                    None => base,
                };
                (s("System"), self.system.uptime_label(), hint)
            }
            Pref::CecWake => (
                s("HDMI control (CEC)"),
                s("Send wake now"),
                env.cec.summary(),
            ),
            Pref::CecActive => (
                s("HDMI input"),
                s("Make active source"),
                s("Tell the TV to switch to this box"),
            ),
            Pref::Display => {
                let link = self.hdmi.as_ref();
                (
                    s("Display link"),
                    link.map(|l| l.value_label()).unwrap_or_default(),
                    link.map(|l| l.hint()).unwrap_or_default(),
                )
            }
            Pref::LiveTv => (
                s("Live TV"),
                s("Open"),
                s("Channels with now and next, signal while you pick"),
            ),
            Pref::TunerScan => (
                s("Scan for channels"),
                s("Open"),
                s("Tune through the chosen network, see progress, stop and carry on later"),
            ),
            Pref::TunerStatus => (
                s("Tuner"),
                s("Open"),
                s("Each frontend: type, lock, level, quality and who is using it"),
            ),
            Pref::Metadata => (
                s("Metadata services"),
                s("Open"),
                s("Posters, plots and cast for sources with none. Off until you add a key and switch a source on"),
            ),
            Pref::GuideBackground => (
                s("Guide in the background"),
                if env.settings.live.guide_background { s("On") } else { s("Off") },
                s("Read the programme guide from the air while nobody is watching"),
            ),
            Pref::GuideQuiet => (
                s("Guide quiet hours"),
                env.settings.live.quiet_label(),
                s("No background tuning during these hours"),
            ),
            Pref::GuideIdle => (
                s("Guide only when idle"),
                if env.settings.live.only_idle { s("On") } else { s("Off") },
                s("Wait until nobody has pressed a key for a while"),
            ),
            Pref::Network => (
                s("Network"),
                s("Open"),
                tv_core::netstatus::summary(&env.network_state, None),
            ),
            Pref::Updates => (s("Updates"), env.updates.value_label(), env.updates.hint()),
            Pref::OsCheck => (
                s("Check for updates"),
                env.os_updates.check_value(),
                env.os_updates.check_hint(),
            ),
            Pref::OsInstall => (
                s("Install updates"),
                env.os_updates.install_value(),
                env.os_updates.install_hint(),
            ),
            Pref::OsRestart => (
                s("Restart to finish"),
                env.os_updates.restart_value(),
                env.os_updates.restart_hint(),
            ),
            Pref::OsSecurity => (
                s("Install security updates automatically"),
                env.os_updates.security_value(),
                env.os_updates.security_hint(),
            ),
            Pref::OsResult => (
                s("Last update result"),
                env.os_updates.result_value(),
                env.os_updates.result_hint(),
            ),
            Pref::Quality => (
                s("Quality"),
                match env.settings.quality {
                    Some(_) => quality_label(env.settings.quality).to_string(),
                    None => env.ladder.row_value(),
                },
                s("Auto steps down when frames are late. Edges stay smooth at every level"),
            ),
            Pref::RenderScale => (
                s("Render scale"),
                match env.settings.render_scale {
                    Some(_) => render_scale_label(env.settings.render_scale).to_string(),
                    None if env.ladder.render_scale < 1.0 => format!(
                        "Auto: {} percent",
                        (env.ladder.render_scale * 100.0).round() as u32
                    ),
                    None => s("Auto: 100 percent"),
                },
                s("Auto lowers the scale only after every quality level is spent. A lower scale is softer"),
            ),
            Pref::ReducedMotion => (
                s("Reduced motion"),
                if env.settings.reduced { s("On") } else { s("Off") },
                s("Fades only, no scale or drift"),
            ),
            Pref::HighContrast => (
                s("High contrast"),
                if env.settings.high_contrast { s("On") } else { s("Off") },
                s("Stronger text, solid panels and a bold focus ring"),
            ),
            Pref::Screensaver => (
                s("Screensaver"),
                idle_label(env.settings.screensaver),
                s("Slow backdrops after the box sits idle"),
            ),
            Pref::Deinterlace => (
                s("Deinterlacing"),
                env.settings.deinterlace.mode.label().to_string(),
                s("Auto removes combing from interlaced channels and files and plays them at the field rate"),
            ),
            Pref::DeinterlaceQuality => (
                s("Deinterlacing quality"),
                env.settings.deinterlace.quality.label().to_string(),
                s("Automatic uses the motion adaptive filter and drops to bob when the GPU is too slow"),
            ),
            Pref::HdrOutput => (
                s("HDR output"),
                if env.settings.hdr_output { s("Auto") } else { s("Off") },
                if crate::edid::display_supports_pq(std::path::Path::new("/sys/class/drm")) {
                    s("The TV reports HDR10 support. Auto sends HDR when the video is HDR")
                } else {
                    s("The TV did not report HDR10 support, HDR video is tone mapped to SDR")
                },
            ),
            Pref::KeyHints => (
                s("Key hints"),
                if env.settings.key_hints { s("On") } else { s("Off") },
                s("Show the keys you can press at the bottom of the screen"),
            ),
            Pref::Overscan => (
                s("Safe area margin"),
                format!("{} percent", env.settings.overscan),
                s("Pulls content in from the screen edge"),
            ),
            Pref::Remote => {
                let (code, url, n) = match &env.remote {
                    Some(r) => (r.service.code(), r.url.clone(), r.service.paired_count()),
                    None => (String::new(), String::new(), 0),
                };
                (
                    s("Phone remote"),
                    format!("Code {code}"),
                    format!("Open {url} on your phone ({n} paired, press OK to forget them)"),
                )
            }
            Pref::Audio(row) => (s(row.label()), env.audio.value(row), env.audio.hint(row)),
            Pref::Subtitle(row) => (
                s(row.label()),
                env.settings.subtitles.value(row),
                s(row.hint()),
            ),
        }
    }

    fn help_text(&self, env: &Env) -> String {
        match self.level {
            Level::Column => registry::category(self.category()).help.to_string(),
            Level::Rows => match self.current_pref() {
                Some(p) => self.data(p, env).2,
                None => {
                    if self.grid.focus().row == self.provider_ids.len() {
                        "Add a server, a folder or a tuner".to_string()
                    } else {
                        "Edit, test, turn off, move up or remove this source".to_string()
                    }
                }
            },
        }
    }

    fn paint_background(&self, p: &mut Painter, lay: &crate::layout::Layout) {
        p.gradient(lay.full, 0.0, INK, Color::hex(0x15202f), 160.0);
        p.radial(
            Rect::new(-300.0, 300.0, 1400.0, 1000.0),
            0.0,
            Color::hex(0x2f6b7a).alpha(0.25),
            Color::hex(0x2f6b7a).alpha(0.0),
        );
        p.radial(
            Rect::new(lay.w - 1100.0, -200.0, 1200.0, 900.0),
            0.0,
            Color::hex(0x2f6b7a).alpha(0.12),
            Color::hex(0x2f6b7a).alpha(0.0),
        );
    }

    fn paint_column(&mut self, p: &mut Painter, env: &Env, px: f32, width: f32) {
        let ids = self.cats_list.clone();
        let room = env.layout.h - HELP_H - 24.0 - 14.0 - CAT_TOP;
        let pitch = CAT_PITCH.min(room / ids.len().max(1) as f32);
        let item_h = (pitch - 8.0).min(CAT_H);
        for (i, id) in ids.iter().enumerate() {
            let cat = registry::category(*id);
            let rect = Rect::new(px, CAT_TOP + i as f32 * pitch, width, item_h);
            let focused = if self.level == Level::Column {
                self.anim.amt(i, 0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let selected = i == self.cat;
            let (f, ring) = ui::hover_split(focused);
            self.hits.item(rect, None, COLUMN_BASE + i, 0);
            ui::glass(p, rect, 28.0, 0.25);
            if selected && self.level == Level::Rows {
                p.fill(rect, 28.0, paper(0.16));
            }
            if f > 0.02 {
                p.glow(rect, 28.0, 30.0, paper(0.25 * f));
            }
            if f > 0.0 {
                p.fill(rect, 28.0, paper(0.10 + 0.86 * f + ui::hover_lift(0.10) * ring));
            }
            crate::glyphs::icon_badge(
                p,
                Rect::new(rect.x + 12.0, rect.y + (item_h - 52.0) * 0.5, 52.0, 52.0),
                cat.icon,
            );
            let text_w = width - 92.0;
            let tight = item_h < 71.0;
            p.text(
                rect.x + 78.0,
                if tight { rect.y + 1.0 } else { rect.y + 4.0 },
                cat.title,
                TextStyle::new(29.0, 700, ui::txt(1.0).mix(INK, f))
                    .width(text_w)
                    .lines(1),
            );
            p.text(
                rect.x + 78.0,
                rect.y + item_h - if tight { 26.5 } else { 31.0 },
                &self.summary_of(*id, env),
                TextStyle::new(21.0, 500, ui::txt(0.62).mix(INK, f))
                    .width(text_w)
                    .lines(1),
            );
        }
    }

    fn paint_sources(&mut self, p: &mut Painter, env: &Env, x: f32, w: f32, visible: Rect) {
        let oy = CONTENT_TOP - self.scroll.offset();
        let n = self.provider_ids.len();
        for (i, id) in self.provider_ids.clone().iter().enumerate() {
            let y = oy + i as f32 * SOURCE_PITCH;
            let panel = Rect::new(x, y, w, SOURCE_H);
            if panel.bottom() < visible.y || y > visible.bottom() {
                continue;
            }
            ui::glass(p, panel, 32.0, 0.25);
            let entry = env
                .data
                .registry
                .configured()
                .iter()
                .find(|e| &e.id == id)
                .cloned();
            let name = entry
                .as_ref()
                .and_then(|e| e.name.clone())
                .unwrap_or_else(|| id.clone());
            let kind = entry.as_ref().map(|e| e.kind.clone()).unwrap_or_default();
            let spec = env.data.registry.config_spec(&kind);
            let icon = spec.map(|s| s.icon).unwrap_or("source");
            crate::view_sources::icon_badge(p, Rect::new(panel.x + 24.0, y + 16.0, 60.0, 60.0), icon);
            let tx = panel.x + 104.0;
            let text_w = (panel.right() - tx - 24.0).max(200.0);
            p.text(
                tx,
                y + 10.0,
                &name,
                TextStyle::new(32.0, 700, ui::txt(1.0)).width(text_w).lines(1),
            );
            let state = self.states.get(id).copied().unwrap_or(SourceState::Checking);
            let user = entry.as_ref().and_then(|e| e.options.get("user").cloned());
            let type_title = spec.map(|s| s.title).unwrap_or(kind.as_str());
            let reason = self.reason_of(id, env);
            let mut line = format!(
                "{type_title}, {}",
                reason.as_deref().unwrap_or_else(|| state.label())
            );
            if let Some(u) = user {
                line.push_str(&format!(", signed in as {u}"));
            }
            let tint = match state {
                SourceState::Connected => Color::hex(0x8fd9a8),
                SourceState::Unreachable => Color::hex(0xff9a8a),
                SourceState::SignedOut => Color::hex(0xf0c674),
                _ => ui::txt(0.6),
            };
            p.text(
                tx,
                y + 52.0,
                &line,
                TextStyle::new(24.0, 500, tint).width(text_w).lines(1),
            );
            let enabled = entry.as_ref().map(|e| e.enabled).unwrap_or(true);
            let remove_label = if self.confirm_remove.as_deref() == Some(id.as_str()) {
                "Confirm"
            } else {
                "Remove"
            };
            let labels = [
                "Edit",
                "Test",
                if enabled { "Disable" } else { "Enable" },
                "Move up",
                remove_label,
            ];
            let gap = 10.0;
            let btn_w = ((panel.w - 48.0 - gap * 4.0) / 5.0).min(170.0);
            let mut bx = panel.x + 24.0;
            for (c, label) in labels.iter().enumerate() {
                let f = if self.level == Level::Rows {
                    self.anim.amt(i, c).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (f, ring) = ui::hover_split(f);
                let rect = Rect::new(bx, y + 108.0, btn_w, 66.0);
                self.hits.item(rect, Some(visible), i, c);
                p.push_scale_about(rect.x + btn_w * 0.5, rect.y + 33.0, 1.0 + 0.07 * f);
                if f > 0.02 {
                    p.glow(rect, 33.0, 36.0, paper(0.3 * f));
                }
                p.fill(rect, 33.0, paper(0.10 + 0.86 * f + ui::hover_lift(0.10) * ring));
                    p.text(
                    rect.x,
                    rect.y + 16.0,
                    label,
                    TextStyle::new(26.0, 700, ui::txt(0.9).mix(INK, f))
                        .width(btn_w)
                        .align(TextAlign::Center)
                        .lines(1),
                );
                p.pop_transform();
                bx += btn_w + gap;
            }
        }
        let add_y = oy + n as f32 * SOURCE_PITCH;
        let panel = Rect::new(x, add_y, w, ROW_H);
        if panel.bottom() >= visible.y && add_y <= visible.bottom() {
            ui::glass(p, panel, 30.0, 0.25);
            let f = if self.level == Level::Rows {
                self.anim.amt(n, 0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (f, ring) = ui::hover_split(f);
            let rect = Rect::new(panel.x + 12.0, add_y + 7.0, panel.w - 24.0, 72.0);
            self.hits.item(panel, Some(visible), n, 0);
            if f > 0.02 {
                p.glow(rect, 36.0, 36.0, paper(0.3 * f));
            }
            p.fill(rect, 36.0, paper(0.10 + 0.86 * f + ui::hover_lift(0.10) * ring));
            p.text(
                rect.x,
                rect.y + 16.0,
                "Add source",
                TextStyle::new(32.0, 700, ui::txt(0.92).mix(INK, f))
                    .width(rect.w)
                    .align(TextAlign::Center),
            );
        }
    }

    fn paint_rows(&mut self, st: &mut Stage, p: &mut Painter, env: &Env, x: f32, w: f32, visible: Rect) {
        let oy = CONTENT_TOP - self.scroll.offset();
        let pill_w = (w * 0.5).clamp(260.0, 480.0);
        for (i, pref) in self.rows.clone().iter().enumerate() {
            let y = oy + i as f32 * ROW_PITCH;
            if y + ROW_H < visible.y || y > visible.bottom() {
                continue;
            }
            let (label, value, _hint) = self.data(*pref, env);
            let panel = Rect::new(x, y, w, ROW_H);
            ui::glass(p, panel, 30.0, 0.25);
            let value_x = panel.right() - 30.0 - pill_w;
            let label_w = (value_x - panel.x - 60.0).max(120.0);
            let label_style = TextStyle::new(28.0, 700, ui::txt(1.0)).width(label_w).lines(2);
            let lines = st.r.measure_text(&label, &label_style).height;
            let text_top = y + (ROW_H - lines) * 0.5;
            if text_top + lines > visible.y {
                p.text(panel.x + 36.0, text_top, &label, label_style);
            }
            let f = if self.level == Level::Rows {
                self.anim.amt(i, 0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (f, ring) = ui::hover_split(f);
            let rect = Rect::new(value_x, y + 7.0, pill_w, 72.0);
            self.hits.item(panel, Some(visible), i, 0);
            p.push_scale_about(rect.x + pill_w * 0.5, rect.y + 36.0, 1.0 + 0.06 * f);
            if f > 0.02 {
                p.glow(rect, 40.0, 40.0, paper(0.3 * f));
            }
            p.fill(rect, 40.0, paper(0.10 + 0.86 * f + ui::hover_lift(0.10) * ring));
            let value_style = TextStyle::new(26.0, 700, ui::txt(0.92).mix(INK, f))
                .width(pill_w - 24.0)
                .align(TextAlign::Center)
                .lines(2);
            let vh = st.r.measure_text(&value, &value_style).height;
            if rect.y + (rect.h + vh) * 0.5 > visible.y {
                p.text(rect.x + 12.0, rect.y + (rect.h - vh) * 0.5, &value, value_style);
            }
            p.pop_transform();
        }
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let e = self.appear.value();
        self.paint_background(p, &lay);
        p.snapshot_backdrop();
        self.hits.begin();
        ui::clock(p, &st.wall, &lay);
        let px = lay.col_x();
        let pw = lay.col_w();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 40.0);

        let col_w = (pw * 0.31).clamp(380.0, 480.0);
        self.paint_column(p, env, px, col_w);

        let pane_x = px + col_w + 36.0;
        let pane_w = pw - col_w - 36.0;
        let cat = registry::category(self.category());
        p.text(
            pane_x,
            CAT_TOP - 4.0,
            cat.title,
            TextStyle::new(46.0, 700, ui::txt(1.0)).width(pane_w).lines(1),
        );

        let bottom = lay.h - HELP_H - HELP_GAP;
        let view_h = (bottom - CONTENT_TOP).max(100.0);
        let total = self.content_height();
        self.scroll.set_extent(total, view_h);
        if self.reveal_focus {
            self.reveal_focus = false;
            let (top, h) = self.span(self.grid.focus().row);
            let spec = tv_core::scroll::ScrollSpec::new(total, view_h, lay.anchor);
            let to = tv_core::scroll::scroll_target(&spec, top, h);
            self.glide_to(to, env.settings.reduced);
        }
        let visible = Rect::new(pane_x - 12.0, CONTENT_TOP - 8.0, pane_w + 24.0, view_h + 8.0);
        p.push_clip(visible);
        if self.category() == CategoryId::Sources {
            self.paint_sources(p, env, pane_x, pane_w, visible);
        } else {
            self.paint_rows(st, p, env, pane_x, pane_w, visible);
        }
        p.pop_clip();

        let strip = Rect::new(px, lay.h - HELP_H - 24.0, pw, HELP_H);
        ui::glass(p, strip, 30.0, 0.35);
        p.text(
            strip.x + 32.0,
            strip.y + 12.0,
            &self.help_text(env),
            TextStyle::new(24.0, 500, ui::txt(0.8))
                .width(strip.w - 64.0)
                .lines(2),
        );
        p.pop_transform();
        p.pop_alpha();
    }
}
