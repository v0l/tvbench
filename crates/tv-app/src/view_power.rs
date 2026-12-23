use std::path::PathBuf;

use glass_bench_core::dialog::{Dialog, DialogResult};
use glass_bench_core::focus::Key;
use glass_bench_core::router::Hits;
use glass_bench_render::Painter;
use glass_bench_ui::{dialog, dialog_layout, register_dialog};
use tv_core::power_request::{PowerAction, REQUEST_DIR, write_request};

use crate::app::Env;
use crate::panel::{Panel, PanelOutcome, PanelRow, show_backdrop};
use crate::stage::Stage;

static MENU_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn ask_for_menu() {
    MENU_ASKED.store(true, std::sync::atomic::Ordering::SeqCst);
    crate::wake::notify();
}

pub fn take_menu_ask() -> bool {
    MENU_ASKED.swap(false, std::sync::atomic::Ordering::SeqCst)
}

pub const MESSAGE_SECS: f32 = 0.8;
pub const GIVE_UP_SECS: f32 = 20.0;

pub const MENU: [PowerAction; 5] = [
    PowerAction::PowerOff,
    PowerAction::Reboot,
    PowerAction::TvStandby,
    PowerAction::TvOn,
    PowerAction::RestartLauncher,
];

pub fn request_dir() -> PathBuf {
    std::env::var_os("TVBENCH_POWER_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(REQUEST_DIR))
}

pub fn title_of(a: PowerAction) -> &'static str {
    match a {
        PowerAction::PowerOff => "Turn off",
        PowerAction::Reboot => "Restart",
        PowerAction::TvStandby => "TV standby",
        PowerAction::TvOn => "TV on",
        PowerAction::RestartLauncher => "Restart app",
    }
}

pub fn detail_of(a: PowerAction) -> &'static str {
    match a {
        PowerAction::PowerOff => "Shut the box down",
        PowerAction::Reboot => "Restart the whole box",
        PowerAction::TvStandby => "Put the TV in standby over HDMI",
        PowerAction::TvOn => "Wake the TV over HDMI",
        PowerAction::RestartLauncher => "Restart tvbench without restarting the box",
    }
}

pub fn notice_of(a: PowerAction) -> &'static str {
    match a {
        PowerAction::PowerOff => "Shutting down",
        PowerAction::Reboot => "Restarting",
        PowerAction::RestartLauncher => "Restarting the app",
        PowerAction::TvStandby | PowerAction::TvOn => "Sending",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Menu,
    Confirm(PowerAction),
    Notice(PowerAction),
}

pub struct PowerView {
    dir: PathBuf,
    stage: Step,
    sel: usize,
    elapsed: f32,
    painted: bool,
    sent: bool,
    problem: Option<String>,
    dialog: Option<Dialog>,
    hits: Hits,
    list: crate::panel_list::PanelList,
}

impl PowerView {
    pub fn new() -> PowerView {
        PowerView::at(request_dir())
    }

    pub fn at(dir: PathBuf) -> PowerView {
        PowerView {
            dir,
            stage: Step::Menu,
            sel: 0,
            elapsed: 0.0,
            painted: false,
            sent: false,
            problem: None,
            dialog: None,
            hits: crate::ui::hits(),
            list: crate::panel_list::PanelList::new(),
        }
    }

    pub fn showing_notice(&self) -> Option<PowerAction> {
        match self.stage {
            Step::Notice(a) => Some(a),
            _ => None,
        }
    }

    pub fn confirming(&self) -> Option<PowerAction> {
        match self.stage {
            Step::Confirm(a) => Some(a),
            _ => None,
        }
    }

    fn count(&self) -> usize {
        match self.stage {
            Step::Menu => MENU.len(),
            Step::Confirm(_) => 2,
            Step::Notice(_) => 1,
        }
    }

    fn send(&mut self, action: PowerAction) -> Result<(), String> {
        write_request(&self.dir, action).map_err(|e| e.to_string())?;
        self.sent = true;
        log::info!("power request {} written", action.name());
        Ok(())
    }

    fn choose(&mut self) -> PanelOutcome {
        match self.stage {
            Step::Menu => {
                let action = MENU[self.sel];
                self.problem = None;
                if action.needs_confirmation() {
                    self.stage = Step::Confirm(action);
                    self.dialog = Some(Dialog::confirm(
                        &format!("{}?", title_of(action)),
                        detail_of(action),
                        title_of(action),
                        "Cancel",
                    ));
                    self.sel = 0;
                    return PanelOutcome::None;
                }
                if action == PowerAction::RestartLauncher {
                    self.begin_notice(action);
                    return PanelOutcome::None;
                }
                match self.send(action) {
                    Ok(()) => {
                        PanelOutcome::CloseWith(format!("{}: sent to the TV", title_of(action)))
                    }
                    Err(e) => {
                        self.problem = Some(e);
                        PanelOutcome::None
                    }
                }
            }
            Step::Confirm(action) => {
                let result = match self.dialog.as_mut() {
                    Some(d) => d.press(Key::Select),
                    None => DialogResult::Cancelled,
                };
                self.dialog = None;
                if result == DialogResult::Chose(1) {
                    self.begin_notice(action);
                } else {
                    self.stage = Step::Menu;
                    self.sel = MENU.iter().position(|a| *a == action).unwrap_or(0);
                }
                PanelOutcome::None
            }
            Step::Notice(_) => PanelOutcome::None,
        }
    }

    fn begin_notice(&mut self, action: PowerAction) {
        self.stage = Step::Notice(action);
        self.sel = 0;
        self.elapsed = 0.0;
        self.painted = false;
        self.sent = false;
    }

    fn header(&self) -> (String, String) {
        match self.stage {
            Step::Menu => (
                "Power".into(),
                self.problem
                    .clone()
                    .unwrap_or_else(|| "Back closes this menu".into()),
            ),
            Step::Confirm(a) => (
                format!("{}?", title_of(a)),
                "Cancel is selected, Back also cancels".into(),
            ),
            Step::Notice(a) => (
                notice_of(a).into(),
                self.problem.clone().unwrap_or_default(),
            ),
        }
    }
}

impl Default for PowerView {
    fn default() -> Self {
        PowerView::new()
    }
}

impl Panel for PowerView {
    fn modal(&self) -> bool {
        true
    }

    fn back(&mut self) -> PanelOutcome {
        match self.stage {
            Step::Menu => PanelOutcome::Close,
            Step::Confirm(a) => {
                self.dialog = None;
                self.stage = Step::Menu;
                self.sel = MENU.iter().position(|m| *m == a).unwrap_or(0);
                PanelOutcome::None
            }
            Step::Notice(_) => PanelOutcome::None,
        }
    }

    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        if let (Step::Confirm(_), Some(d)) = (self.stage, self.dialog.as_mut()) {
            return match key {
                Key::Left | Key::Right => {
                    d.press(key);
                    self.sel = d.focus();
                    PanelOutcome::None
                }
                Key::Select => self.choose(),
                _ => PanelOutcome::None,
            };
        }
        let n = self.count();
        match key {
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Down => self.sel = (self.sel + 1).min(n - 1),
            Key::Select => return self.choose(),
            _ => {}
        }
        PanelOutcome::None
    }

    fn step(&mut self, dt: f32, _env: &Env) {
        self.list.step(&self.hits, dt);
        let Step::Notice(action) = self.stage else {
            return;
        };
        self.elapsed += dt;
        if !self.sent {
            if self.painted
                && self.elapsed >= MESSAGE_SECS
                && let Err(e) = self.send(action)
            {
                self.problem = Some(e);
                self.stage = Step::Menu;
                self.sel = MENU.iter().position(|m| *m == action).unwrap_or(0);
            }
        } else if self.elapsed >= MESSAGE_SECS + GIVE_UP_SECS {
            self.problem = Some("Nothing happened, the power helper is not running".into());
            self.stage = Step::Menu;
            self.sel = MENU.iter().position(|m| *m == action).unwrap_or(0);
        }
    }

    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        show_backdrop(p, env);
        if let Some(d) = &self.dialog {
            let skin = crate::ui::skin();
            let l = dialog_layout(&mut st.r, &skin, d, env.layout.full);
            self.hits.begin();
            register_dialog(&mut self.hits, &l);
            dialog(p, &skin, d, &l, 1.0);
            return;
        }
        let rows = self.rows();
        let (title, sub) = self.header();
        self.list.paint(
            p,
            &mut self.hits,
            env,
            &crate::panel_list::ListLook::of(&title, &sub, &rows, self.sel),
        );
        if matches!(self.stage, Step::Notice(_)) {
            self.painted = true;
        }
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        if row < self.count() {
            self.sel = row;
        }
    }

    fn focus_cell(&mut self, row: usize, col: usize) {
        match self.dialog.as_mut() {
            Some(d) => {
                d.set_focus(col);
                self.sel = d.focus();
            }
            None => self.focus_at(row),
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        match self.stage {
            Step::Menu => MENU
                .iter()
                .map(|a| PanelRow {
                    title: title_of(*a).into(),
                    detail: detail_of(*a).into(),
                    ..PanelRow::default()
                })
                .collect(),
            Step::Confirm(a) => vec![
                PanelRow {
                    title: "Cancel".into(),
                    detail: "Go back without doing anything".into(),
                    ..PanelRow::default()
                },
                PanelRow {
                    title: title_of(a).into(),
                    detail: detail_of(a).into(),
                    ..PanelRow::default()
                },
            ],
            Step::Notice(a) => vec![PanelRow {
                title: notice_of(a).into(),
                detail: "This takes a few seconds".into(),
                ..PanelRow::default()
            }],
        }
    }

    fn selected(&self) -> usize {
        self.sel
    }
}
