use glass_bench_render::{Painter, Quality, TextAlign, TextStyle};
use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::{Color, Rect};
use tv_core::motion::{Tween, curve, time};

use crate::app::Env;
use crate::pointer::{Hits, Pointable};
use crate::stage::Stage;
use crate::ui::{self, FocusAnim, INK, paper};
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

const SCROLL_TOP_CLEARANCE: f32 = 150.0;
const SCROLL_BOTTOM_CLEARANCE: f32 = 110.0;
const SECTION_HEAD: f32 = 70.0;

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
    LiveTv,
    TunerStatus,
    TunerScan,
    OsCheck,
    OsInstall,
    OsRestart,
    OsSecurity,
    OsResult,
    System,
    Benchmark,
    CecWake,
    CecActive,
    Display,
    HdrOutput,
    Deinterlace,
    DeinterlaceQuality,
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
        &self.grid
    }

    fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        SettingsView::press(self, key, env)
    }

    fn show_focus(&mut self, on: bool) {
        if on {
            self.anim.sync(&self.grid, false);
        } else {
            self.anim.blur(&self.grid);
        }
    }
}

impl Pointable for SettingsView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, _env: &mut Env) -> bool {
        if !self.grid.focus_at(row, col) {
            return false;
        }
        self.anim.moved_to(self.grid.focus());
        self.anim.sync(&self.grid, false);
        true
    }

    fn nav(&mut self, n: tv_core::focus::Nav, _env: &mut Env) -> bool {
        let before = self.grid.focus();
        let moved = self.grid.navigate(n);
        if moved && self.grid.focus() != before {
            self.anim.moved_to(self.grid.focus());
            self.anim.sync(&self.grid, false);
            self.reveal_focus = true;
        }
        moved
    }

    fn key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press(key, env)
    }

    fn scroll(&mut self, _at: (f32, f32), _dx: f32, dy: f32, direct: bool, env: &mut Env) -> bool {
        let to = (self.scroll_to + dy).clamp(0.0, self.max_scroll);
        if to == self.scroll_to {
            return false;
        }
        self.scroll_to = to;
        if direct || env.settings.reduced {
            self.scroll = to;
        }
        true
    }

    fn indicator(&self, env: &Env) -> Option<crate::pointer::Indicator> {
        if self.max_scroll <= 0.0 {
            return None;
        }
        let view = env.layout.h - 150.0;
        let total = self.max_scroll + view;
        Some(crate::pointer::Indicator {
            start: (self.scroll / total).clamp(0.0, 1.0),
            size: (view / total).clamp(0.05, 1.0),
            track: Rect::new(env.layout.right() + 56.0, 170.0, 6.0, view - 40.0),
        })
    }
}

pub struct SettingsView {
    pub grid: FocusGrid,
    pub anim: FocusAnim,
    appear: Tween,
    scroll: f32,
    scroll_to: f32,
    max_scroll: f32,
    reveal_focus: bool,
    pub pref_rows: Vec<Pref>,
    pub provider_ids: Vec<String>,
    states: std::collections::HashMap<String, SourceState>,
    state_jobs: Vec<(String, crate::jobs::Job<SourceStateResult>)>,
    reasons: std::collections::HashMap<String, Option<ProviderError>>,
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
        let mut states = std::collections::HashMap::new();
        let mut state_jobs = Vec::new();
        for e in env.data.registry.configured() {
            if e.enabled {
                states.insert(e.id.clone(), SourceState::Checking);
                state_jobs.push((e.id.clone(), env.data.source_state_job(e.id.clone())));
            } else {
                states.insert(e.id.clone(), SourceState::Disabled);
            }
        }
        let mut pref_rows = vec![
            Pref::Quality,
            Pref::RenderScale,
            Pref::ReducedMotion,
            Pref::HighContrast,
            Pref::Screensaver,
            Pref::Overscan,
            Pref::KeyHints,
        ];
        if env.remote.is_some() {
            pref_rows.insert(0, Pref::Remote);
        }
        let pref_rows = pref_rows
            .into_iter()
            .chain(
                crate::subtitle_prefs::ROWS
                    .iter()
                    .map(|r| Pref::Subtitle(*r)),
            )
            .chain(crate::audio_control::ROWS.iter().map(|r| Pref::Audio(*r)))
            .collect::<Vec<_>>();
        let mut pref_rows = pref_rows;
        pref_rows.push(Pref::CecWake);
        pref_rows.push(Pref::CecActive);
        pref_rows.push(Pref::Updates);
        pref_rows.push(Pref::Network);
        if env.data.registry.entries().iter().any(|e| e.kind == "tuner") {
            pref_rows.push(Pref::LiveTv);
            pref_rows.push(Pref::TunerStatus);
            pref_rows.push(Pref::TunerScan);
        }
        if env.os_updates.available() {
            pref_rows.push(Pref::OsCheck);
            pref_rows.push(Pref::OsInstall);
            if env.os_updates.reboot_required() {
                pref_rows.push(Pref::OsRestart);
            }
            pref_rows.push(Pref::OsSecurity);
            pref_rows.push(Pref::OsResult);
        }
        pref_rows.push(Pref::System);
        pref_rows.push(Pref::Benchmark);
        pref_rows.push(Pref::HdrOutput);
        pref_rows.push(Pref::Deinterlace);
        pref_rows.push(Pref::DeinterlaceQuality);
        if crate::hdmi_link::HdmiLink::load().is_some() {
            pref_rows.push(Pref::Display);
        }
        let mut specs = Vec::new();
        for _ in 0..provider_ids.len() {
            specs.push(RowSpec::strip(SOURCE_BUTTONS));
        }
        specs.push(RowSpec::strip(1));
        for _ in &pref_rows {
            specs.push(RowSpec::strip(1));
        }
        let mut grid = FocusGrid::new(specs);
        grid.set_focus(0, 0);
        let mut anim = FocusAnim::new();
        anim.sync(&grid, true);
        SettingsView {
            grid,
            anim,
            appear: Tween::new(0.0),
            scroll: 0.0,
            scroll_to: 0.0,
            max_scroll: 0.0,
            reveal_focus: false,
            pref_rows,
            provider_ids,
            states,
            state_jobs,
            reasons: std::collections::HashMap::new(),
            confirm_remove: None,
            system: crate::diag::SystemInfo::load(),
            hdmi: crate::hdmi_link::HdmiLink::load(),
            bench: crate::bench::last::LastRun::load(),
            t: 0.0,
            hits: Hits::default(),
        }
    }

    pub fn shows_restart(&self) -> bool {
        self.pref_rows.contains(&Pref::OsRestart)
    }

    pub fn row_of(&self, pref: Pref) -> Option<usize> {
        self.pref_rows
            .iter()
            .position(|p| *p == pref)
            .map(|i| i + self.provider_ids.len() + 1)
    }

    pub fn focus_cell(&mut self, row: usize, col: usize) {
        let max = self.grid.row_count().saturating_sub(1);
        self.grid.set_focus(row.min(max), col);
        self.anim.moved_to(self.grid.focus());
        self.anim.sync(&self.grid, true);
        self.reveal_focus = true;
    }

    pub fn focus_row(&mut self, row: usize) {
        let max = self.grid.row_count().saturating_sub(1);
        self.grid.set_focus(row.min(max), 0);
        self.anim.moved_to(self.grid.focus());
        self.anim.sync(&self.grid, true);
    }

    pub fn open(&mut self, reduced: bool) {
        self.appear
            .retarget(1.0, if reduced { 0.0 } else { time::SCREEN }, curve::SCREEN);
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        let before = self.grid.focus();
        match self.grid.press(key) {
            Action::Moved => {
                let f = self.grid.focus();
                if f != before {
                    self.anim.moved_to(f);
                    self.anim.sync(&self.grid, false);
                    self.reveal_focus = true;
                }
                Outcome::None
            }
            Action::Back => Outcome::Back,
            Action::Blocked(Key::Up) => Outcome::FocusMenu,
            Action::Select => self.select(env),
            _ if matches!(key, Key::Left | Key::Right) => self.nudge(key, env),
            _ => Outcome::None,
        }
    }

    fn nudge(&mut self, key: Key, env: &mut Env) -> Outcome {
        let f = self.grid.focus();
        let n = self.provider_ids.len() + 1;
        if f.row < n {
            return Outcome::None;
        }
        if let Some(Pref::Subtitle(row)) = self.pref_rows.get(f.row - n) {
            let dir = if key == Key::Left { -1 } else { 1 };
            env.settings.subtitles.adjust(*row, dir);
            return Outcome::SubtitlesChanged;
        }
        if let Some(Pref::Audio(row)) = self.pref_rows.get(f.row - n) {
            let dir = if key == Key::Left { -1 } else { 1 };
            return if env.audio.adjust(*row, dir) {
                Outcome::AudioChanged
            } else {
                Outcome::None
            };
        }
        Outcome::None
    }

    fn select(&mut self, env: &mut Env) -> Outcome {
        let f = self.grid.focus();
        let count = self.provider_ids.len();
        let n = count + 1;
        if f.row == count {
            return Outcome::Sources(SourceCmd::Add);
        }
        if f.row < count {
            let id = self.provider_ids[f.row].clone();
            if self.confirm_remove.as_deref() == Some(id.as_str()) && f.col == 4 {
                self.confirm_remove = None;
                return Outcome::Sources(SourceCmd::Remove(id));
            }
            self.confirm_remove = None;
            return match f.col {
                0 => Outcome::Sources(SourceCmd::Edit { id, test: false }),
                1 => Outcome::Sources(SourceCmd::Edit { id, test: true }),
                2 => Outcome::Sources(SourceCmd::Toggle(id)),
                3 => Outcome::Sources(SourceCmd::Up(id)),
                _ => {
                    self.confirm_remove = Some(id.clone());
                    Outcome::Toast(format!("Press again to remove {id}"))
                }
            };
        }
        match self.pref_rows[f.row - n] {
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
                    crate::audio_control::Row::Receiver => {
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
            Pref::Display => {
                self.hdmi = crate::hdmi_link::HdmiLink::load();
                return Outcome::Toast("Display link refreshed".into());
            }
            Pref::Network => return Outcome::OpenNetwork,
            Pref::LiveTv => return Outcome::OpenChannels,
            Pref::TunerStatus => return Outcome::OpenTuner,
            Pref::TunerScan => return Outcome::OpenScan,
            Pref::Updates => {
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

    fn row_span(&self, row: usize) -> (f32, f32) {
        let providers = self.provider_ids.len();
        if row < providers {
            let y = 290.0 + row as f32 * 130.0;
            (y, y + 110.0)
        } else if row == providers {
            let y = 290.0 + providers as f32 * 130.0;
            (y, y + 86.0)
        } else {
            let first = 290.0 + (providers + 1) as f32 * 130.0 - 22.0 + 84.0;
            let y = first + (row - providers - 1) as f32 * 98.0;
            (y, y + 86.0)
        }
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        self.poll_states();
        self.t += dt;
        self.anim.step(dt, env.settings.reduced);
        self.appear.step(dt);
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let e = self.appear.value();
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
        p.snapshot_backdrop();
        self.hits.begin();
        ui::clock(p, &st.wall, &lay);
        let px = lay.col_x();
        let pw = lay.col_w();

        p.push_alpha(e);
        let n_prov = self.provider_ids.len();
        let (span_top, span_bottom) = self.row_span(self.grid.focus().row);
        let last_bottom = self.row_span(self.grid.row_count().saturating_sub(1)).1;
        let bottom_limit = lay.h - SCROLL_BOTTOM_CLEARANCE;
        self.max_scroll = (last_bottom + 24.0 - bottom_limit).max(0.0);
        if self.reveal_focus {
            self.reveal_focus = false;
            let spec = tv_core::scroll::ScrollSpec::new(
                last_bottom + 24.0 + SCROLL_BOTTOM_CLEARANCE,
                lay.h,
                lay.anchor,
            )
            .clearance(SCROLL_TOP_CLEARANCE + SECTION_HEAD);
            self.scroll_to = tv_core::scroll::scroll_target(&spec, span_top, span_bottom - span_top);
        }
        self.scroll_to = self.scroll_to.clamp(0.0, self.max_scroll);
        self.scroll +=
            (self.scroll_to - self.scroll) * if env.settings.reduced { 1.0 } else { 0.25 };
        let visible = Rect::new(
            0.0,
            SCROLL_TOP_CLEARANCE,
            lay.w,
            bottom_limit - SCROLL_TOP_CLEARANCE,
        );
        let _ = n_prov;
        p.push_clip(Rect::new(
            lay.full.x,
            if self.scroll > 1.0 { 150.0 } else { lay.full.y },
            lay.full.w,
            lay.full.bottom(),
        ));
        p.push_translate(0.0, (1.0 - e) * 40.0 - self.scroll);
        let top_cut = self.scroll + 150.0 - (1.0 - e) * 40.0;
        if top_cut <= 250.0 {
            p.text(
                px,
                190.0,
                "Sources",
                TextStyle::new(52.0, 700, crate::ui::txt(1.0)),
            );
        }
        let n = self.provider_ids.len();
        for (i, id) in self.provider_ids.iter().enumerate() {
            let y = 290.0 + i as f32 * 130.0;
            if y < top_cut {
                continue;
            }
            let panel = Rect::new(px, y, pw, 110.0);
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
            let btn_w = 150.0;
            let btn_gap = 12.0;
            let btn_x = panel.right() - 32.0 - (btn_w * 5.0 + btn_gap * 4.0);
            let text_w = (btn_x - panel.x - 40.0 - 24.0).max(200.0);
            let kind = entry.as_ref().map(|e| e.kind.clone()).unwrap_or_default();
            let spec = env.data.registry.config_spec(&kind);
            let icon = spec.map(|s| s.icon).unwrap_or("source");
            crate::view_sources::icon_badge(
                p,
                Rect::new(panel.x + 28.0, y + 25.0, 60.0, 60.0),
                icon,
            );
            let tx = panel.x + 108.0;
            let text_w = text_w - 68.0;
            p.text(
                tx,
                y + 14.0,
                &name,
                TextStyle::new(34.0, 700, crate::ui::txt(1.0))
                    .width(text_w)
                    .lines(1),
            );
            let state = self
                .states
                .get(id)
                .copied()
                .unwrap_or(SourceState::Checking);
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
                _ => crate::ui::txt(0.6),
            };
            p.text(
                tx,
                y + 62.0,
                &line,
                TextStyle::new(26.0, 500, tint).width(text_w).lines(1),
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
            let mut x = btn_x;
            for (c, label) in labels.iter().enumerate() {
                let f = self.anim.amt(i, c).clamp(0.0, 1.0);
                let (f, ring) = ui::hover_split(f);
                let w = btn_w;
                let rect = Rect::new(x, y + 15.0, w, 80.0);
                self.hits
                    .item(rect.translate(0.0, -self.scroll), Some(visible), i, c);
                p.push_scale_about(rect.x + w * 0.5, rect.y + 40.0, 1.0 + 0.07 * f);
                if f > 0.02 {
                    p.glow(rect, 40.0, 40.0, paper(0.3 * f));
                }
                p.fill(rect, 40.0, paper(0.10 + 0.86 * f));
                if ring > 0.02 {
                    p.ring(rect.inflate(2.0), 42.0, 4.0, paper(0.95 * ring));
                }
                p.text(
                    rect.x,
                    rect.y + 22.0,
                    label,
                    TextStyle::new(28.0, 700, crate::ui::txt(0.9).mix(INK, f))
                        .width(w)
                        .align(TextAlign::Center)
                        .lines(1),
                );
                p.pop_transform();
                x += w + btn_gap;
            }
        }
        let add_y = 290.0 + n as f32 * 130.0;
        if add_y >= top_cut {
            let panel = Rect::new(px, add_y, pw, 86.0);
            ui::glass(p, panel, 30.0, 0.25);
            let f = self.anim.amt(n, 0).clamp(0.0, 1.0);
            let (f, ring) = ui::hover_split(f);
            let rect = Rect::new(panel.x + 12.0, add_y + 7.0, panel.w - 24.0, 72.0);
            self.hits
                .item(panel.translate(0.0, -self.scroll), Some(visible), n, 0);
            if f > 0.02 {
                p.glow(rect, 36.0, 36.0, paper(0.3 * f));
            }
            p.fill(rect, 36.0, paper(0.10 + 0.86 * f));
            if ring > 0.02 {
                p.ring(rect.inflate(2.0), 38.0, 4.0, paper(0.95 * ring));
            }
            p.text(
                rect.x,
                rect.y + 16.0,
                "Add source",
                TextStyle::new(32.0, 700, crate::ui::txt(0.92).mix(INK, f))
                    .width(rect.w)
                    .align(TextAlign::Center),
            );
        }
        let n = n + 1;
        let base = 290.0 + n as f32 * 130.0 - 22.0;
        if base + 60.0 >= top_cut {
            p.text(
                px,
                base,
                "Display",
                TextStyle::new(46.0, 700, crate::ui::txt(1.0)),
            );
        }
        for (i, pref) in self.pref_rows.iter().enumerate() {
            let y = base + 84.0 + i as f32 * 98.0;
            if y < top_cut {
                continue;
            }
            let panel = Rect::new(px, y, pw, 86.0);
            ui::glass(p, panel, 30.0, 0.25);
            let remote_hint;
            let update_hint;
            let network_hint;
            let system_hint;
            let cec_hint;
            let display_hint;
            let display_value;
            let bench_value;
            let bench_hint;
            let audio_hint;
            let os_hint;
            let (label, value, hint) = match pref {
                Pref::Benchmark => {
                    let (v, h) = match &self.bench {
                        Some(b) => (b.headline.clone(), b.path.clone()),
                        None => (
                            "No run yet".to_string(),
                            "Run tvbench --bench over ssh, see docs/benchmark.md".to_string(),
                        ),
                    };
                    bench_value = v;
                    bench_hint = h;
                    ("Benchmark", bench_value.clone(), bench_hint.as_str())
                }
                Pref::System => {
                    let base = format!("{}. {}", self.system.hint(), env.ladder.diag());
                    system_hint = match &self.hdmi {
                        Some(l) => format!("{base}. link {}", l.summary()),
                        None => base,
                    };
                    ("System", self.system.uptime_label(), system_hint.as_str())
                }
                Pref::CecWake => {
                    cec_hint = env.cec.summary();
                    (
                        "HDMI control (CEC)",
                        "Send wake now".to_string(),
                        cec_hint.as_str(),
                    )
                }
                Pref::CecActive => (
                    "HDMI input",
                    "Make active source".to_string(),
                    "Tell the TV to switch to this box",
                ),
                Pref::Display => {
                    let link = self.hdmi.as_ref();
                    display_hint = link.map(|l| l.hint()).unwrap_or_default();
                    display_value = link.map(|l| l.value_label()).unwrap_or_default();
                    ("Display link", display_value.clone(), display_hint.as_str())
                }
                Pref::LiveTv => (
                    "Live TV",
                    "Open".to_string(),
                    "Channels with now and next, signal while you pick",
                ),
                Pref::TunerScan => (
                    "Scan for channels",
                    "Open".to_string(),
                    "Tune through the chosen network, see progress, stop and carry on later",
                ),
                Pref::TunerStatus => (
                    "Tuner",
                    "Open".to_string(),
                    "Each frontend: type, lock, level, quality and who is using it",
                ),
                Pref::Network => {
                    network_hint = tv_core::netstatus::summary(&env.network_state, None);
                    ("Network", "Open".to_string(), network_hint.as_str())
                }
                Pref::Updates => {
                    update_hint = env.updates.hint();
                    ("Updates", env.updates.value_label(), update_hint.as_str())
                }
                Pref::OsCheck => {
                    os_hint = env.os_updates.check_hint();
                    (
                        "Check for updates",
                        env.os_updates.check_value(),
                        os_hint.as_str(),
                    )
                }
                Pref::OsInstall => {
                    os_hint = env.os_updates.install_hint();
                    (
                        "Install updates",
                        env.os_updates.install_value(),
                        os_hint.as_str(),
                    )
                }
                Pref::OsRestart => {
                    os_hint = env.os_updates.restart_hint();
                    (
                        "Restart to finish",
                        env.os_updates.restart_value(),
                        os_hint.as_str(),
                    )
                }
                Pref::OsSecurity => {
                    os_hint = env.os_updates.security_hint();
                    (
                        "Install security updates automatically",
                        env.os_updates.security_value(),
                        os_hint.as_str(),
                    )
                }
                Pref::OsResult => {
                    os_hint = env.os_updates.result_hint();
                    (
                        "Last update result",
                        env.os_updates.result_value(),
                        os_hint.as_str(),
                    )
                }
                Pref::Quality => (
                    "Quality",
                    match env.settings.quality {
                        Some(_) => quality_label(env.settings.quality).to_string(),
                        None => env.ladder.row_value(),
                    },
                    "Auto steps down when frames are late. Edges stay smooth at every level",
                ),
                Pref::RenderScale => (
                    "Render scale",
                    match env.settings.render_scale {
                        Some(_) => render_scale_label(env.settings.render_scale).to_string(),
                        None if env.ladder.render_scale < 1.0 => format!(
                            "Auto: {} percent",
                            (env.ladder.render_scale * 100.0).round() as u32
                        ),
                        None => "Auto: 100 percent".to_string(),
                    },
                    "Auto lowers the scale only after every quality level is spent. A lower scale is softer",
                ),
                Pref::ReducedMotion => (
                    "Reduced motion",
                    if env.settings.reduced { "On" } else { "Off" }.to_string(),
                    "Fades only, no scale or drift",
                ),
                Pref::HighContrast => (
                    "High contrast",
                    if env.settings.high_contrast {
                        "On"
                    } else {
                        "Off"
                    }
                    .to_string(),
                    "Stronger text, solid panels and a bold focus ring",
                ),
                Pref::Screensaver => (
                    "Screensaver",
                    idle_label(env.settings.screensaver),
                    "Slow backdrops after the box sits idle",
                ),
                Pref::Deinterlace => (
                    "Deinterlacing",
                    env.settings.deinterlace.mode.label().to_string(),
                    "Auto removes combing from interlaced channels and files and plays them at the field rate",
                ),
                Pref::DeinterlaceQuality => (
                    "Deinterlacing quality",
                    env.settings.deinterlace.quality.label().to_string(),
                    "Automatic uses the motion adaptive filter and drops to bob when the GPU is too slow",
                ),
                Pref::HdrOutput => (
                    "HDR output",
                    if env.settings.hdr_output {
                        "Auto"
                    } else {
                        "Off"
                    }
                    .to_string(),
                    if crate::edid::display_supports_pq(std::path::Path::new("/sys/class/drm")) {
                        "The TV reports HDR10 support. Auto sends HDR when the video is HDR"
                    } else {
                        "The TV did not report HDR10 support, HDR video is tone mapped to SDR"
                    },
                ),
                Pref::KeyHints => (
                    "Key hints",
                    if env.settings.key_hints { "On" } else { "Off" }.to_string(),
                    "Show the keys you can press at the bottom of the screen",
                ),
                Pref::Overscan => (
                    "Safe area margin",
                    format!("{} percent", env.settings.overscan),
                    "Pulls content in from the screen edge",
                ),
                Pref::Remote => {
                    let (code, url, n) = match &env.remote {
                        Some(r) => (r.service.code(), r.url.clone(), r.service.paired_count()),
                        None => (String::new(), String::new(), 0),
                    };
                    remote_hint =
                        format!("Open {url} on your phone ({n} paired, press OK to forget them)");
                    ("Phone remote", format!("Code {code}"), remote_hint.as_str())
                }
                Pref::Audio(row) => {
                    audio_hint = env.audio.hint(*row);
                    (row.label(), env.audio.value(*row), audio_hint.as_str())
                }
                Pref::Subtitle(row) => {
                    (row.label(), env.settings.subtitles.value(*row), row.hint())
                }
            };
            let value_x = panel.right() - 40.0 - 360.0;
            p.text(
                panel.x + 40.0,
                y + 8.0,
                label,
                TextStyle::new(32.0, 700, crate::ui::txt(1.0)).width(600.0),
            );
            p.text(
                panel.x + 40.0,
                y + 50.0,
                hint,
                TextStyle::new(23.0, 400, crate::ui::txt(0.55))
                    .width((value_x - panel.x - 80.0).min(800.0))
                    .lines(1),
            );
            let f = self.anim.amt(n + i, 0).clamp(0.0, 1.0);
            let (f, ring) = ui::hover_split(f);
            let rect = Rect::new(value_x, y + 7.0, 360.0, 72.0);
            self.hits.item(
                Rect::new(panel.x, y, panel.w, 86.0).translate(0.0, -self.scroll),
                Some(visible),
                n + i,
                0,
            );
            p.push_scale_about(rect.x + 180.0, rect.y + 36.0, 1.0 + 0.06 * f);
            if f > 0.02 {
                p.glow(rect, 40.0, 40.0, paper(0.3 * f));
            }
            p.fill(rect, 40.0, paper(0.10 + 0.86 * f));
            if ring > 0.02 {
                p.ring(rect.inflate(2.0), 42.0, 4.0, paper(0.95 * ring));
            }
            p.text(
                rect.x,
                rect.y + 16.0,
                &value,
                TextStyle::new(32.0, 700, crate::ui::txt(0.92).mix(INK, f))
                    .width(360.0)
                    .align(TextAlign::Center),
            );
            p.pop_transform();
        }
        p.pop_transform();
        p.pop_clip();
        p.pop_alpha();
    }
}
