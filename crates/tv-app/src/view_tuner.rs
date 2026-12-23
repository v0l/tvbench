use glass_bench_core::focus::Key;
use glass_bench_render::Painter;
use tv_core::media::FrontendRow;

use crate::app::Env;
use crate::jobs::Job;
use crate::panel::{Panel, PanelOutcome, PanelRow, show_backdrop};
use crate::stage::Stage;
use glass_bench_core::router::Hits;

type Groups = Vec<(String, Vec<FrontendRow>)>;

pub struct TunerView {
    pub groups: Groups,
    job: Option<Job<Groups>>,
    pub loading: bool,
    sel: usize,
    age: f32,
    hits: Hits,
    list: crate::panel_list::PanelList,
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
                mark: None,
            });
            if f.in_use
                && let Some(last) = out.last_mut()
            {
                last.detail = format!(
                    "{}  {}  level {} quality {}",
                    last.detail, state, f.reading.strength, f.reading.quality
                );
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
            hits: crate::ui::hits(),
            list: crate::panel_list::PanelList::new(),
        }
    }

    pub fn with_groups(groups: Groups) -> TunerView {
        TunerView {
            groups,
            job: None,
            loading: false,
            sel: 0,
            age: f32::NEG_INFINITY,
            hits: crate::ui::hits(),
            list: crate::panel_list::PanelList::new(),
        }
    }
}

impl Panel for TunerView {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        let n = rows_of(&self.groups).len();
        match key {
            Key::Select => PanelOutcome::Close,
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
        self.list.step(&self.hits, dt);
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
        show_backdrop(p, env);
        let rows = rows_of(&self.groups);
        let sub = if self.loading {
            "Asking the tuner".to_string()
        } else {
            let busy = rows.iter().filter(|r| r.meter.is_some()).count();
            format!("{} frontends, {} in use", rows.len(), busy)
        };
        self.list.paint(
            p,
            &mut self.hits,
            env,
            &crate::panel_list::ListLook::of("Tuner", &sub, &rows, self.sel),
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
