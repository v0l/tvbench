use glass_bench_render::Painter;
use tv_core::focus::Key;
use tv_core::media::FrontendRow;

use crate::app::Env;
use crate::jobs::Job;
use crate::panel::{ListLook, Panel, PanelOutcome, PanelRow, paint_backdrop, paint_list};
use crate::pointer::Hits;
use crate::stage::Stage;

type Groups = Vec<(String, Vec<FrontendRow>)>;

pub struct TunerView {
    pub groups: Groups,
    job: Option<Job<Groups>>,
    pub loading: bool,
    sel: usize,
    age: f32,
    hits: Hits,
}

pub fn rows_of(groups: &Groups) -> Vec<PanelRow> {
    let mut out = Vec::new();
    for (name, rows) in groups {
        for f in rows {
            let kind = if f.kind.is_empty() {
                "idle"
            } else {
                f.kind.as_str()
            };
            let state = if f.in_use {
                format!(
                    "In use by another client, {} MHz, {}",
                    f.freq_mhz,
                    if f.reading.locked {
                        "locked"
                    } else {
                        "no lock"
                    }
                )
            } else {
                "Free".to_string()
            };
            out.push(PanelRow {
                title: format!("{name}  tuner {}", f.index + 1),
                detail: format!("{} {}", f.name, kind).trim().to_string(),
                value: if f.in_use {
                    format!("{}%  {}%", f.reading.strength, f.reading.quality)
                } else {
                    state.clone()
                },
                dim: !f.in_use,
                meter: f.in_use.then_some(f.reading.quality),
                bad: f.in_use && !f.reading.locked,
            });
            if f.in_use {
                if let Some(last) = out.last_mut() {
                    last.detail = format!(
                        "{}  {}  level {} quality {}",
                        last.detail, state, f.reading.strength, f.reading.quality
                    );
                }
            }
        }
    }
    out
}

impl TunerView {
    pub fn new(env: &Env) -> TunerView {
        TunerView {
            groups: Vec::new(),
            job: Some(env.data.frontends_job()),
            loading: true,
            sel: 0,
            age: 0.0,
            hits: Hits::default(),
        }
    }

    pub fn with_groups(groups: Groups) -> TunerView {
        TunerView {
            groups,
            job: None,
            loading: false,
            sel: 0,
            age: 0.0,
            hits: Hits::default(),
        }
    }
}

impl Panel for TunerView {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        let n = rows_of(&self.groups).len();
        match key {
            Key::Back | Key::Select => PanelOutcome::Close,
            Key::Up => {
                self.sel = self.sel.saturating_sub(1);
                PanelOutcome::None
            }
            Key::Down => {
                if self.sel + 1 < n {
                    self.sel += 1;
                }
                PanelOutcome::None
            }
            _ => PanelOutcome::None,
        }
    }

    fn step(&mut self, dt: f32, env: &Env) {
        if let Some(job) = &mut self.job
            && let Some(g) = job.poll()
        {
            self.groups = g;
            self.job = None;
            self.loading = false;
        } else if self.job.as_ref().is_some_and(|j| !j.is_pending()) {
            self.job = None;
            self.loading = false;
        }
        self.age += dt;
        if self.job.is_none() && self.age >= 2.0 {
            self.age = 0.0;
            self.job = Some(env.data.frontends_job());
        }
    }

    fn paint(&mut self, _st: &mut Stage, p: &mut Painter, env: &Env) {
        paint_backdrop(p, env);
        let rows = rows_of(&self.groups);
        let sub = if self.loading {
            "Asking the tuner".to_string()
        } else {
            let busy = rows.iter().filter(|r| r.meter.is_some()).count();
            format!("{} frontends, {} in use", rows.len(), busy)
        };
        paint_list(
            p,
            &mut self.hits,
            env,
            &ListLook {
                title: "Tuner",
                sub: &sub,
                header_meter: None,
                rows: &rows,
                selected: self.sel,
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
        rows_of(&self.groups)
    }

    fn selected(&self) -> usize {
        self.sel
    }
}
