use glass_bench_render::{Painter, TextAlign, TextStyle};
use tv_core::geom::{Color, Rect};
use tv_core::provider::ProviderError;

use crate::app::Env;
use crate::ui::{self, INK, paper};
use crate::view_home::{Outcome, SourceCmd};

use super::{CONTENT_TOP, Level, ROW_H, SOURCE_H, SOURCE_PITCH, SettingsView, SourceState};

impl SettingsView {
    pub(super) fn select_source(&mut self, f: tv_core::focus::Focus) -> Outcome {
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
        Some(tv_core::network::failure_text(
            env.network,
            &err,
            host.as_deref(),
        ))
    }

    pub fn state_of(&self, id: &str) -> Option<SourceState> {
        self.states.get(id).copied()
    }

    pub(super) fn paint_sources(&mut self, p: &mut Painter, env: &Env, x: f32, w: f32, visible: Rect) {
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

}
