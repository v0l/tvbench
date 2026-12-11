use super::*;

impl SourceUi {
    pub fn step(&mut self, ed: &Editor, dt: f32, env: &Env) {
        if self.last_stage.is_none() {
            self.last_stage = Some(std::mem::discriminant(&ed.stage));
        }
        self.t += dt;
        self.appear.step(dt);
        let kind = std::mem::discriminant(&ed.stage);
        if self.last_stage != Some(kind) {
            self.last_stage = Some(kind);
            self.appear.snap(0.0);
            self.appear.retarget(
                1.0,
                if env.settings.reduced {
                    0.0
                } else {
                    time::SCREEN
                },
                curve::SCREEN,
            );
            let s = ed.selected() as f32;
            self.sel.snap(s);
            self.scroll
                .restore(glass_bench_core::scroll::ScrollSnapshot { offset: 0.0 });
            self.keys = ui::FocusAnim::new();
            self.last_key_focus = None;
        }
        if let Some(kb) = ed.keyboard() {
            let f = kb.focus();
            if self.last_key_focus != Some(f) {
                self.keys.moved_to(Focus { row: f.0, col: f.1 });
                self.keys.sync(kb.grid(), self.last_key_focus.is_none());
                self.last_key_focus = Some(f);
            }
        }
        let selected = ed.selected();
        self.sel.set_target(selected as f32);
        let visible = self.visible.max(1);
        let rows = self.rows(ed).len() as f32;
        let spec = tv_core::scroll::ScrollSpec::new(rows, visible as f32, env.layout.anchor);
        let first = tv_core::scroll::scroll_target(&spec, selected as f32, 1.0).round();
        self.scroll.set_reduced(env.settings.reduced);
        self.scroll.set_extent(rows, visible as f32);
        self.scroll.scroll_to(first);
        if env.settings.reduced {
            let s = self.sel.target;
            self.sel.snap(s);
        } else {
            self.sel.step(dt);
        }
        self.scroll.step(dt);
        self.keys.step(dt, env.settings.reduced);
    }

    pub(super) fn title(&self, ed: &Editor) -> (String, String) {
        let spec_title = ed.spec.as_ref().map(|s| s.title).unwrap_or("source");
        match &ed.stage {
            Stage::Pick { .. } => (
                "Add a source".into(),
                "Pick the kind of source to add".into(),
            ),
            Stage::Form { .. } => {
                let name = ed.values.get("name").cloned().unwrap_or_default();
                let sub = ed
                    .spec
                    .as_ref()
                    .map(|s| s.description.to_string())
                    .unwrap_or_default();
                match ed.mode {
                    Mode::Add => (format!("Add {spec_title}"), sub),
                    Mode::Edit => (
                        format!("Edit {}", if name.is_empty() { spec_title } else { &name }),
                        sub,
                    ),
                }
            }
            Stage::Keyboard { key, .. } => {
                let label = match *key {
                    "username" => "User name".to_string(),
                    "password" => "Password".to_string(),
                    "address" => "Add by address".to_string(),
                    k => ed
                        .spec
                        .as_ref()
                        .and_then(|s| s.get(k))
                        .map(|f| f.label.to_string())
                        .unwrap_or_default(),
                };
                let help = ed
                    .spec
                    .as_ref()
                    .and_then(|s| s.get(key))
                    .map(|f| f.help.to_string())
                    .unwrap_or_default();
                (label, help)
            }
            Stage::Folder { path, .. } => ("Choose a folder".into(), path.clone()),
            Stage::Found { .. } => (
                ed.spec
                    .as_ref()
                    .and_then(|s| s.discovery.as_ref())
                    .map(|d| d.label.to_string())
                    .unwrap_or_else(|| "Found".into()),
                "Pick one to fill in the address".into(),
            ),
            Stage::Working { what } => (what.clone(), "This can take a few seconds".into()),
            Stage::QuickConnect { .. } => (
                "Quick Connect".into(),
                "On a device that is already signed in, open Quick Connect and enter this code"
                    .into(),
            ),
            Stage::Done => ("Saved".into(), String::new()),
        }
    }

    pub(super) fn rows(&self, ed: &Editor) -> Vec<ListRow> {
        match &ed.stage {
            Stage::Pick { .. } => ed
                .types()
                .iter()
                .map(|t| ListRow {
                    title: t.title.into(),
                    value: String::new(),
                    detail: t.description.into(),
                    error: false,
                    icon: Some(t.icon),
                })
                .collect(),
            Stage::Form { .. } => ed
                .rows()
                .into_iter()
                .map(|r| ListRow {
                    title: r.label,
                    value: r.value,
                    error: r.error.is_some(),
                    detail: r.error.unwrap_or(r.help),
                    icon: None,
                })
                .collect(),
            Stage::Found { list, .. } => {
                let mut v: Vec<ListRow> = list
                    .iter()
                    .map(|f| ListRow {
                        title: f.label.clone(),
                        value: String::new(),
                        detail: f.detail.clone(),
                        error: false,
                        icon: ed.spec.as_ref().map(|s| s.icon),
                    })
                    .collect();
                v.push(plain("Back to the form"));
                v
            }
            Stage::Folder {
                path,
                entries,
                notice,
                ..
            } => {
                let mut v = vec![
                    ListRow {
                        detail: notice.clone().unwrap_or_else(|| path.clone()),
                        error: notice.is_some(),
                        ..plain("Use this folder")
                    },
                    plain("Up one level"),
                    plain("Cancel"),
                ];
                v.extend(entries.iter().map(|e| plain(e)));
                v
            }
            Stage::QuickConnect { .. } => vec![plain("Cancel")],
            _ => Vec::new(),
        }
    }

    pub(super) fn status_lines(&self, ed: &Editor) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        if !matches!(ed.stage, Stage::Form { .. }) {
            return out;
        }
        if let Some(n) = &ed.notice {
            for line in n.lines().take(4) {
                out.push((line.to_string(), false));
            }
        }
        match &ed.test {
            TestState::Idle => {}
            TestState::Running => out.push(("Testing the connection".into(), false)),
            TestState::Passed(r) => {
                for l in r.lines.iter().take(4) {
                    out.push((l.clone(), false));
                }
            }
            TestState::Failed(e) => out.push((format!("Test failed: {e}"), true)),
        }
        out.truncate(4);
        out
    }

    pub fn paint(&mut self, ed: &Editor, st: &mut Canvas, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        p.gradient(lay.full, 0.0, INK, Color::hex(0x161f33), 160.0);
        p.radial(
            Rect::new(-200.0, 200.0, 1500.0, 1100.0),
            0.0,
            Color::hex(0x3b4f8a).alpha(0.26),
            Color::hex(0x3b4f8a).alpha(0.0),
        );
        p.radial(
            Rect::new(lay.w - 820.0, -300.0, 1200.0, 900.0),
            0.0,
            Color::hex(0x2f7a5f).alpha(0.18),
            Color::hex(0x2f7a5f).alpha(0.0),
        );
        p.snapshot_backdrop();
        self.hits.begin();
        let e = self.appear.value();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 36.0);
        if !self.heading.is_empty() {
            p.text(
                lay.col_x(),
                58.0,
                self.heading,
                TextStyle::new(38.0, 700, txt(0.7)),
            );
            ui::clock(p, &st.wall, &lay);
        }
        if ed.keyboard().is_some() {
            self.paint_keyboard(ed, st, p, env);
        } else if ed.is_picking() {
            self.paint_pick(ed, st, p, env);
        } else {
            self.paint_list(ed, st, p, env);
        }
        p.pop_transform();
        p.pop_alpha();
    }

}
