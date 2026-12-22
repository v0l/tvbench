use tv_core::provider::ProviderError;

use crate::app::Env;
use crate::view_home::{Outcome, SourceCmd};

use super::{SettingsView, SourceState};

impl SettingsView {
    pub(super) fn select_source(&mut self, f: glass_bench_core::focus::Focus) -> Outcome {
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

    pub fn is_checking_sources(&self) -> bool {
        !self.state_jobs.is_empty()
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
        Some(tv_core::network::network_failure_text(
            env.network,
            &err,
            host.as_deref(),
        ))
    }

    pub fn state_of(&self, id: &str) -> Option<SourceState> {
        self.states.get(id).copied()
    }
}
