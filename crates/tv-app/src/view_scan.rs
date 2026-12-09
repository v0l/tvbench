use std::sync::Arc;

use glass_bench_render::Painter;
use tv_core::focus::Key;
use tv_providers::tuner::TunerBackend;
use tv_providers::tuner::connector::{self, ScanView};
use tv_providers::tuner::scan::Collect;

use crate::app::Env;
use crate::panel::{ListLook, Panel, PanelOutcome, PanelRow, paint_backdrop, paint_list};
use crate::pointer::Hits;
use crate::stage::Stage;

pub struct ScanJob {
    pub id: String,
    pub plan: String,
    pub backend: Arc<dyn TunerBackend>,
    pub table: Vec<tv_providers::tuner::Tune>,
    pub timing: Collect,
}

pub struct ScanScreen {
    job: Option<ScanJob>,
    view: ScanView,
    hint: Option<String>,
    id: String,
    plan: String,
    sel: usize,
    started: bool,
    hits: Hits,
}

fn quality_of(label: &str) -> Option<u8> {
    let at = label.find("quality ")?;
    label[at + 8..]
        .trim_end_matches('%')
        .split('%')
        .next()?
        .trim()
        .parse()
        .ok()
}

pub fn rows_of(v: &ScanView) -> Vec<PanelRow> {
    v.lines
        .iter()
        .rev()
        .map(|(khz, label)| PanelRow {
            title: format!("{} MHz", khz / 1000),
            detail: label.clone(),
            value: String::new(),
            dim: label == "no signal",
            meter: quality_of(label),
            bad: false,
        })
        .collect()
}

impl ScanScreen {
    pub fn new(job: ScanJob) -> ScanScreen {
        let hint = connector::resume_hint(&job.id, &job.plan);
        ScanScreen {
            id: job.id.clone(),
            plan: job.plan.clone(),
            job: Some(job),
            view: connector::scan_view(),
            hint,
            sel: 0,
            started: false,
            hits: Hits::default(),
        }
    }

    fn start(&mut self, fresh: bool) {
        if let Some(j) = self.job.take() {
            connector::start_scan(j.id, j.backend, j.plan, j.table, j.timing, fresh);
            self.started = true;
        }
    }

    pub fn running(&self) -> bool {
        self.view.running
    }

    pub fn headline(&self) -> String {
        if let Some(e) = &self.view.error {
            return e.clone();
        }
        if !self.started {
            return "Press Select to scan for channels".into();
        }
        if self.view.running {
            format!(
                "Transponder {} of {}, {} services found. Back stops the scan",
                (self.view.done + 1).min(self.view.total.max(1)),
                self.view.total.max(1),
                self.view.found
            )
        } else {
            format!(
                "Scan stopped or finished: {} of {} transponders, {} services",
                self.view.done, self.view.total, self.view.found
            )
        }
    }
}

impl Panel for ScanScreen {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        match key {
            Key::Back => {
                if self.view.running {
                    connector::cancel_scan();
                    PanelOutcome::None
                } else {
                    PanelOutcome::Close
                }
            }
            Key::Select => {
                if !self.started {
                    self.start(false);
                } else if !self.view.running {
                    return PanelOutcome::Close;
                }
                PanelOutcome::None
            }
            Key::Up => {
                self.sel = self.sel.saturating_sub(1);
                PanelOutcome::None
            }
            Key::Down => {
                self.sel += 1;
                PanelOutcome::None
            }
            _ => PanelOutcome::None,
        }
    }

    fn step(&mut self, _dt: f32, _env: &Env) {
        if self.started {
            self.view = connector::scan_view();
        }
    }

    fn paint(&mut self, _st: &mut Stage, p: &mut Painter, env: &Env) {
        paint_backdrop(p, env);
        let rows = rows_of(&self.view);
        let sub = if !self.started {
            self.hint
                .clone()
                .unwrap_or_else(|| "Tunes through the network and lists what it finds".into())
        } else {
            self.headline()
        };
        let sel = self.sel.min(rows.len().saturating_sub(1));
        let header = (self.started && self.view.total > 0).then(|| {
            (
                (self.view.done * 100 / self.view.total.max(1)).min(100) as u8,
                format!("{} of {}", self.view.done, self.view.total),
            )
        });
        paint_list(
            p,
            &mut self.hits,
            env,
            &ListLook {
                title: "Scan for channels",
                sub: &sub,
                header_meter: header.as_ref().map(|(q, t)| (*q, t.as_str())),
                rows: &rows,
                selected: sel,
            },
        );
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        self.sel = row;
    }

    fn rows(&self) -> Vec<PanelRow> {
        rows_of(&self.view)
    }

    fn selected(&self) -> usize {
        self.sel
    }
}

impl ScanScreen {
    pub fn plan(&self) -> &str {
        &self.plan
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}
