use super::*;

impl Panel for MetadataView {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        if let Some(e) = &mut self.entry {
            match e.kb.press(key) {
                KeyOutcome::Done => self.save_entry(),
                KeyOutcome::None | KeyOutcome::Back => {}
            }
            return PanelOutcome::None;
        }
        match key {
            Key::Up => self.move_sel(false),
            Key::Down => self.move_sel(true),
            Key::Select => return self.act(),
            _ => {}
        }
        PanelOutcome::None
    }

    fn step(&mut self, dt: f32, env: &Env) {
        self.t += dt;
        self.list.step(&self.hits, dt);
        self.gate = env.metadata_view.gate;
        self.current = env
            .metadata_view
            .status
            .as_ref()
            .and_then(|s| s.current.clone());
        if let Some((svc, job)) = &mut self.testing
            && let Some(r) = job.poll()
        {
            let svc = *svc;
            self.results.retain(|(s, _)| *s != svc);
            self.results.push((svc, r));
            self.testing = None;
        }
        if let Some(e) = &self.entry {
            let f = e.kb.focus();
            if self.last_key_focus != Some(f) {
                self.keys.moved_to(Focus { row: f.0, col: f.1 });
                self.keys.sync(e.kb.grid(), self.last_key_focus.is_none());
                self.last_key_focus = Some(f);
            }
        } else {
            self.last_key_focus = None;
        }
        self.keys.step(dt, env.settings.reduced);
    }

    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        show_backdrop(p, env);
        if let Some(e) = &self.entry {
            self.hits.begin();
            let title = if e.pin {
                "TheTVDB subscriber PIN".to_string()
            } else {
                format!("{} key", service_name(e.service))
            };
            osk::show_entry(
                st,
                p,
                &mut self.hits,
                &env.layout,
                &osk::EntryPaint {
                    kb: &e.kb,
                    keys: &self.keys,
                    time: self.t,
                    reduced: env.settings.reduced,
                    title: &title,
                    line: "Use Show to check what you typed",
                    line_color: txt(0.7),
                },
            );
            return;
        }
        let rows: Vec<PanelRow> = self.rows().into_iter().map(|r| r.row).collect();
        let sub = match (&self.message, &self.testing) {
            (_, Some(_)) => "Asking the service".to_string(),
            (Some(m), _) => m.clone(),
            _ => "Off by default. Only a title and year are sent, never paths or server names"
                .to_string(),
        };
        self.list.paint(
            p,
            &mut self.hits,
            env,
            &crate::panel_list::ListLook::of("Metadata", &sub, &rows, self.sel),
        );
        if let (Some(at), Some(logo)) = (self.list.mark(), st.tmdb_logo()) {
            glass_bench_ui::cover_image(
                p,
                glass_bench_ui::CoverLayer {
                    tex: logo.tex,
                    size: logo.size,
                    fade: logo.fade,
                },
                at,
                0.0,
                (0.5, 0.5),
                crate::theme::Hue::Image.color(),
                1.0,
            );
        }
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        if self.rows().get(row).is_some_and(|r| r.act.is_some()) {
            self.sel = row;
        }
    }

    fn focus_cell(&mut self, row: usize, col: usize) {
        if let Some(e) = &mut self.entry {
            e.kb.focus_cell(row, col);
        } else {
            self.focus_at(row);
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        MetadataView::rows(self)
            .into_iter()
            .map(|r| r.row)
            .collect()
    }

    fn selected(&self) -> usize {
        self.sel
    }

    fn close_keyboard(&mut self) -> bool {
        self.entry.take().is_some()
    }

    fn keyboard(&self) -> Option<&Keyboard> {
        self.entry.as_ref().map(|e| &e.kb)
    }

    fn edit(&mut self, ed: Edit) {
        if let Some(e) = &mut self.entry {
            e.kb.edit(ed);
        }
    }

    fn submit(&mut self) -> crate::panel::PanelOutcome {
        if self.entry.is_some() {
            self.save_entry();
        }
        crate::panel::PanelOutcome::None
    }

    fn nav(&mut self, n: Nav) {
        if let Some(e) = &mut self.entry {
            e.kb.navigate(n);
        }
    }

    fn busy(&self) -> bool {
        self.testing.is_some()
    }
}
