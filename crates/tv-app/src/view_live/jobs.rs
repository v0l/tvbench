use super::*;

impl LiveView {
    pub fn step(&mut self, dt: f32, env: &Env) {
        self.fit(env);
        self.clock += dt;
        if self.clock >= 1.0 {
            self.clock = 0.0;
            self.now = self.clock_now();
            self.model.set_now(self.now);
        }
        self.sync_extent();
        self.scroll.set_reduced(env.settings.reduced);
        self.scroll.step(dt);
        let mut pulled = false;
        if let Some(p) = self.phone.as_mut() {
            p.step(dt);
            pulled = p.take_refresh();
        }
        if pulled {
            log::info!("live guide pulled to refresh");
            let top = self.phone.as_ref().map_or(0, |p| p.top_row()) + self.geo.visible;
            self.start_refresh(env, "Reading the guide from the air", top);
        }
        if let Some(s) = self.chip_state.as_mut() {
            s.step(dt);
        }
        self.entry_age += dt;
        if self.entry_age >= ENTRY_SECS {
            self.entry.clear();
        }
        self.poll_lineup(env);
        self.sync_guide_status(env);
        self.poll_guides();
        self.poll_programme(env);
        self.poll_logos();
        self.poll_refresh();
        self.start_guide_batch(env);
        self.poll_signal(dt, env);
        self.maybe_auto_refresh(dt, env);
        self.sync_grid();
    }

    pub(super) fn poll_lineup(&mut self, env: &Env) {
        let Some(job) = &mut self.lineup_job else {
            return;
        };
        match job.poll() {
            Some(list) => {
                self.lineup_job = None;
                self.loading = false;
                self.model = EpgModel::new(epg_channels(&list), self.now, 3 * 3600);
                let wanted: Vec<(MediaId, String)> = self
                    .model
                    .channels()
                    .iter()
                    .filter(|c| !c.radio)
                    .map(|c| (c.id.clone(), c.name.clone()))
                    .collect();
                self.logo_job = Some(env.data.logos_job(wanted));
                self.fit(env);
                self.rebuild_grid();
                self.auto.cancel();
            }
            None if !job.is_pending() => {
                self.lineup_job = None;
                self.loading = false;
            }
            None => {}
        }
    }

    pub(super) fn poll_logos(&mut self) {
        let Some(job) = &mut self.logo_job else {
            return;
        };
        match job.poll() {
            Some(list) => {
                self.logo_job = None;
                self.model.set_logos(&list);
            }
            None if !job.is_pending() => self.logo_job = None,
            None => {}
        }
    }

    pub(super) fn poll_programme(&mut self, env: &Env) {
        let Some(panel) = self.panel.clone() else {
            self.prog_asked = None;
            self.prog_job = None;
            return;
        };
        let key = (panel.row, panel.event);
        if self.prog_asked != Some(key) {
            self.prog_asked = Some(key);
            self.prog_job = None;
            self.prog_info = None;
            let Some(c) = self.model.channel(panel.row) else {
                return;
            };
            let Some(e) = c.events.get(panel.event) else {
                return;
            };
            let q = tv_core::metadata::programme::ProgrammeQuery {
                title: e.title.clone(),
                description: e.description.clone(),
                genre: e.genre.clone(),
                crid_series: e.crid_series.clone(),
                crid_episode: e.crid_episode.clone(),
            };
            let source = c.id.provider.clone();
            self.prog_job = Some((key, env.data.programme_job(source, q)));
            return;
        }
        let Some((k, job)) = &mut self.prog_job else {
            return;
        };
        let k = *k;
        match job.poll() {
            Some(ProgrammeOutcome::Found(info)) => {
                self.prog_job = None;
                self.prog_info = Some((k, *info));
            }
            Some(_) => self.prog_job = None,
            None if !job.is_pending() => self.prog_job = None,
            None => {}
        }
    }

    pub fn metadata_wants(&self) -> MetadataWants {
        let mut logos: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for c in self.model.channels().iter().filter(|c| !c.radio) {
            logos
                .entry(c.id.provider.clone())
                .or_default()
                .push(c.name.clone());
        }
        let mut programmes: std::collections::BTreeMap<
            String,
            Vec<tv_core::metadata::programme::ProgrammeQuery>,
        > = Default::default();
        let now = self.model.now();
        for c in self.model.channels().iter().filter(|c| !c.radio) {
            for e in c.events.iter().filter(|e| e.end > now).take(2) {
                programmes.entry(c.id.provider.clone()).or_default().push(
                    tv_core::metadata::programme::ProgrammeQuery {
                        title: e.title.clone(),
                        description: e.description.clone(),
                        genre: e.genre.clone(),
                        crid_series: e.crid_series.clone(),
                        crid_episode: e.crid_episode.clone(),
                    },
                );
            }
        }
        (
            logos.into_iter().collect(),
            programmes.into_iter().collect(),
        )
    }

    pub fn set_programme_info_for_test(
        &mut self,
        info: tv_core::metadata::programme::ProgrammeInfo,
    ) {
        if let Some(p) = &self.panel {
            let key = (p.row, p.event);
            self.prog_asked = Some(key);
            self.prog_info = Some((key, info));
        }
    }

    pub(super) fn poll_guides(&mut self) {
        let Some(job) = &mut self.guide_job else {
            return;
        };
        match job.poll() {
            Some(list) => {
                self.guide_job = None;
                for (id, progs) in list {
                    self.model.set_events(&id, epg_events(&progs));
                }
                self.sync_grid();
            }
            None if !job.is_pending() => self.guide_job = None,
            None => {}
        }
    }

    pub(super) fn sync_guide_status(&mut self, env: &Env) {
        let gv = &env.guide_view;
        self.guide_busy = gv.waiting() || gv.active;
        self.guide_line = gv.line(crate::live::local_hm);
        let key = self
            .guide_row_asked()
            .and_then(|r| self.model.channel(r))
            .map(|c| c.id.id.clone())
            .unwrap_or_default();
        self.empty_text = gv.empty_channel_text(&key);
        if gv.generation != self.seen_generation {
            self.seen_generation = gv.generation;
            self.reload_guides = true;
        }
    }

    pub(super) fn start_guide_batch(&mut self, env: &Env) {
        if self.guide_job.is_some() || self.loading {
            return;
        }
        let r = self.visible_range();
        let page = self.geo.visible;
        let from = r.start.saturating_sub(page);
        let to = r.end + page;
        let ids = if self.reload_guides {
            self.reload_guides = false;
            let mut ids = self.model.row_ids(from, to);
            ids.truncate(BATCH);
            ids
        } else {
            self.model.rows_missing_guide(from, to, BATCH)
        };
        if !ids.is_empty() {
            self.guide_job = Some(env.data.guides_job(ids));
        }
    }

    pub(super) fn poll_refresh(&mut self) {
        let Some(job) = &mut self.refresh_job else {
            return;
        };
        match job.poll() {
            Some(Ok(note)) => {
                self.refresh_job = None;
                self.status = if note.is_empty() {
                    "Guide refreshed".to_string()
                } else {
                    note
                };
                self.model.invalidate_guides();
                self.guide_job = None;
            }
            Some(Err(e)) => {
                self.refresh_job = None;
                self.status = e;
            }
            None if !job.is_pending() => self.refresh_job = None,
            None => {}
        }
    }

    pub(super) fn poll_signal(&mut self, dt: f32, env: &Env) {
        if let Some(j) = &mut self.signal_job {
            match j.poll() {
                Some(r) => {
                    self.signal = r;
                    self.signal_job = None;
                }
                None if !j.is_pending() => self.signal_job = None,
                None => {}
            }
        }
        self.signal_age += dt;
        if self.watching || self.signal_job.is_some() || self.signal_age < 2.0 {
            return;
        }
        if let Some(c) = self.model.focused_channel() {
            self.signal_age = 0.0;
            self.signal_job = Some(env.data.signal_job(c.id.clone()));
        }
    }

    pub(super) fn maybe_auto_refresh(&mut self, dt: f32, env: &Env) {
        self.idle += dt;
        self.auto_clock += std::time::Duration::from_secs_f32(dt.max(0.0));
        if !self.reads_its_lineup
            || self.watching
            || self.loading
            || self.refresh_job.is_some()
            || !self.auto.is_ready(self.auto_clock)
            || self.idle < AUTO_IDLE_SECS
            || self.model.count() == 0
        {
            return;
        }
        let frame = std::time::Duration::from_secs_f32(env.ladder.interval_ms().max(1.0) / 1000.0);
        self.auto.rearm(
            tv_core::retry::Outcome::Wait(AUTO_EVERY),
            self.auto_clock,
            frame,
        );
        self.start_refresh(
            env,
            "Updating the guide in the background",
            self.model.focus_row(),
        );
    }

    pub(super) fn follow_focus(&mut self) {
        self.sync_extent();
        if let Some(rows) = self.held_px.take() {
            self.scroll.restore(ScrollSnapshot {
                offset: rows * self.metrics().pitch(),
            });
            self.follow = false;
            self.last_focus_row = self.focus_index();
            return;
        }
        let idx = self.focus_index();
        if self.follow || idx != self.last_focus_row {
            self.last_focus_row = idx;
            self.follow = false;
            let goal = self.scroll_goal();
            if (goal - self.scroll.target()).abs() > 0.5 {
                self.scroll.scroll_to(goal);
            }
        }
    }
}
