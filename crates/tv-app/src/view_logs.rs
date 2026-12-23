use std::path::PathBuf;

use glass_bench_core::focus::Key;
use glass_bench_render::Painter;

use crate::app::Env;
use crate::logging;
use crate::panel::{Panel, PanelOutcome, PanelRow, show_backdrop};
use crate::stage::Stage;
use glass_bench_core::router::Hits;

pub const SHOWN_LINES: usize = 200;
pub const LEVEL_CHOICES: [(&str, &str); 3] =
    [("info", "Info"), ("debug", "Debug"), ("trace", "Trace")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Path,
    Level,
    Show,
    CopyPath,
}

pub const ACTS: [Act; 4] = [Act::Path, Act::Level, Act::Show, Act::CopyPath];

pub struct LogsView {
    dir: PathBuf,
    pub level: String,
    pub lines: Option<Vec<String>>,
    sel: usize,
    menu_sel: usize,
    message: Option<String>,
    hits: Hits,
    list: crate::panel_list::PanelList,
}

pub fn level_label(level: &str) -> &str {
    LEVEL_CHOICES
        .iter()
        .find(|(k, _)| *k == level)
        .map(|(_, l)| *l)
        .unwrap_or(level)
}

pub fn next_level(level: &str) -> &'static str {
    let i = LEVEL_CHOICES.iter().position(|(k, _)| *k == level);
    match i {
        Some(i) => LEVEL_CHOICES[(i + 1) % LEVEL_CHOICES.len()].0,
        None => LEVEL_CHOICES[0].0,
    }
}

pub fn size_label(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} bytes")
    }
}

pub fn line_row(line: &str) -> PanelRow {
    let mut parts = line.splitn(5, ' ');
    let (time, level, target, thread, message) = (
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
        parts.next().unwrap_or(""),
    );
    if message.is_empty() || !time.ends_with('Z') {
        return PanelRow {
            title: line.to_string(),
            dim: true,
            ..PanelRow::default()
        };
    }
    PanelRow {
        title: message.to_string(),
        detail: format!(
            "{} {level} {target} {thread}",
            time.get(11..23).unwrap_or(time)
        ),
        bad: level == "ERROR" || level == "WARN",
        dim: level == "DEBUG" || level == "TRACE",
        ..PanelRow::default()
    }
}

impl LogsView {
    pub fn new() -> LogsView {
        LogsView::at(crate::config::config_dir())
    }

    pub fn at(dir: PathBuf) -> LogsView {
        let level = logging::saved_level(&dir).unwrap_or_else(|| "info".into());
        LogsView {
            dir,
            level,
            lines: None,
            sel: 0,
            menu_sel: 0,
            message: None,
            hits: crate::ui::hits(),
            list: crate::panel_list::PanelList::new(),
        }
    }

    pub fn path(&self) -> PathBuf {
        logging::log_path(&self.dir)
    }

    fn menu_rows(&self) -> Vec<PanelRow> {
        let path = self.path();
        let bytes = logging::total_bytes(&self.dir);
        let overridden = logging::env_overrides();
        ACTS.iter()
            .map(|a| match a {
                Act::Path => PanelRow {
                    title: "Log file".into(),
                    detail: path.display().to_string(),
                    value: size_label(bytes),
                    ..PanelRow::default()
                },
                Act::Level => PanelRow {
                    title: "Level".into(),
                    detail: if overridden {
                        "RUST_LOG or TVBENCH_TRACE is set and wins until the app starts without it"
                            .into()
                    } else {
                        "Debug and Trace write much more, use them only while chasing a problem"
                            .into()
                    },
                    value: level_label(&self.level).into(),
                    ..PanelRow::default()
                },
                Act::Show => PanelRow {
                    title: format!("Show the last {SHOWN_LINES} lines"),
                    detail: "Newest at the bottom. Back returns here".into(),
                    ..PanelRow::default()
                },
                Act::CopyPath => PanelRow {
                    title: "Copy path".into(),
                    detail: "Put the log file path on the clipboard".into(),
                    ..PanelRow::default()
                },
            })
            .collect()
    }

    fn set_level(&mut self, level: &str) {
        let saved = tv_core::store::config_store(&self.dir)
            .and_then(|s| s.set_setting(&tv_store::settings::LOG_LEVEL, &level.to_string()));
        match saved {
            Ok(()) => {
                self.level = level.to_string();
                logging::set_saved_level(level);
                log::info!("log level set to {level} from Settings");
                self.message = None;
            }
            Err(e) => {
                log::warn!("cannot save the log level: {e}");
                self.message = Some(format!("Cannot save the level: {e}"));
            }
        }
    }

    fn act(&mut self) -> PanelOutcome {
        match ACTS.get(self.menu_sel) {
            Some(Act::Level) => {
                let next = next_level(&self.level);
                self.set_level(next);
            }
            Some(Act::Show) => {
                logging::flush();
                let lines = logging::last_lines(&self.dir, SHOWN_LINES);
                self.sel = lines.len().saturating_sub(1);
                self.lines = Some(lines);
            }
            Some(Act::CopyPath) | Some(Act::Path) => {
                return PanelOutcome::Copy(self.path().display().to_string());
            }
            None => {}
        }
        PanelOutcome::None
    }

    fn count(&self) -> usize {
        match &self.lines {
            Some(l) => l.len(),
            None => ACTS.len(),
        }
    }
}

impl Default for LogsView {
    fn default() -> Self {
        LogsView::new()
    }
}

impl Panel for LogsView {
    fn back(&mut self) -> PanelOutcome {
        if self.lines.take().is_some() {
            PanelOutcome::None
        } else {
            PanelOutcome::Close
        }
    }

    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        let n = self.count();
        let sel = if self.lines.is_some() {
            &mut self.sel
        } else {
            &mut self.menu_sel
        };
        match key {
            Key::Up => *sel = sel.saturating_sub(1),
            Key::Down => {
                if *sel + 1 < n {
                    *sel += 1;
                }
            }
            Key::Select if self.lines.is_none() => return self.act(),
            _ => {}
        }
        PanelOutcome::None
    }

    fn step(&mut self, dt: f32, _env: &Env) {
        self.list.step(&self.hits, dt);
    }

    fn paint(&mut self, _st: &mut Stage, p: &mut Painter, env: &Env) {
        show_backdrop(p, env);
        let rows = self.rows();
        let selected = self.selected();
        let sub = match (&self.lines, &self.message) {
            (Some(l), _) if l.is_empty() => "The log is empty".to_string(),
            (Some(l), _) => format!("{} lines, secrets hidden", l.len()),
            (None, Some(m)) => m.clone(),
            (None, None) => "What the app did, for finding out what went wrong".to_string(),
        };
        self.list.paint(
            p,
            &mut self.hits,
            env,
            &crate::panel_list::ListLook::of("Logs", &sub, &rows, selected),
        );
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        if row < self.count() {
            if self.lines.is_some() {
                self.sel = row;
            } else {
                self.menu_sel = row;
            }
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        match &self.lines {
            Some(lines) => lines.iter().map(|l| line_row(l)).collect(),
            None => self.menu_rows(),
        }
    }

    fn selected(&self) -> usize {
        if self.lines.is_some() {
            self.sel
        } else {
            self.menu_sel
        }
    }
}
