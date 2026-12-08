use tv_core::provider::ProviderError;
use tv_core::registry::MergedRow;

use crate::data::{Data, HomeRow, RowJob, RowState};
use crate::jobs::Job;

pub struct HomeLoader {
    data: Data,
    merged: Option<Job<Vec<MergedRow>>>,
    rows: Vec<(MergedRow, Option<RowJob>, RowState)>,
    diag: Option<Job<Vec<(String, ProviderError)>>>,
    diag_started: bool,
    pub problems: Vec<String>,
    pub failed: Vec<(String, ProviderError)>,
    started_rows: bool,
    done: bool,
}

impl HomeLoader {
    pub fn start(data: &Data) -> HomeLoader {
        HomeLoader {
            data: data.clone(),
            merged: Some(data.merged_rows_job()),
            rows: Vec::new(),
            diag: None,
            diag_started: false,
            problems: data
                .failures
                .iter()
                .map(|(id, e)| format!("{id}: {e}"))
                .collect(),
            started_rows: false,
            done: false,
            failed: Vec::new(),
        }
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    pub fn is_pending(&self) -> bool {
        !self.done
    }

    pub fn rows(&self) -> Vec<HomeRow> {
        self.rows
            .iter()
            .map(|(m, _, s)| HomeRow {
                merged: m.clone(),
                state: s.clone(),
            })
            .collect()
    }

    pub fn poll(&mut self) -> bool {
        if self.done {
            return false;
        }
        let mut changed = false;
        if let Some(job) = &mut self.merged
            && let Some(merged) = job.poll()
        {
            self.merged = None;
            self.started_rows = true;
            for m in merged {
                let job = self.data.row_job(m.clone());
                self.rows.push((m, Some(job), RowState::Loading));
            }
            changed = true;
        } else if self
            .merged
            .as_ref()
            .map(|j| !j.is_pending())
            .unwrap_or(false)
        {
            self.merged = None;
            self.started_rows = true;
            changed = true;
        }
        for (_, job, state) in &mut self.rows {
            if let Some(j) = job
                && let Some(s) = j.poll()
            {
                *state = s;
                *job = None;
                changed = true;
            }
        }
        if self.started_rows && self.rows.iter().all(|(_, j, _)| j.is_none()) {
            let any_ready = self
                .rows
                .iter()
                .any(|(_, _, s)| matches!(s, RowState::Ready(v) if !v.is_empty()));
            if any_ready {
                self.done = true;
                return true;
            }
            if !self.diag_started {
                self.diag_started = true;
                self.diag = Some(self.data.diagnose_job());
            }
            if let Some(j) = &mut self.diag {
                if let Some(found) = j.poll() {
                    for (name, e) in found {
                        self.failed.push((name, e));
                    }
                    self.done = true;
                    changed = true;
                } else if !j.is_pending() {
                    self.done = true;
                    changed = true;
                }
            }
        }
        changed
    }
}
