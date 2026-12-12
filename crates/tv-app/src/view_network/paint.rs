use super::*;

impl NetworkView {
    pub(super) fn heading(&self) -> (String, String) {
        match &self.page {
            Page::Main => ("Network".into(), summary(&self.state, self.snap.as_ref())),
            Page::Wifi => ("Wi-Fi".into(), "Pick a network".into()),
            Page::Net(ap) => (ap.ssid.clone(), "Saved network".into()),
            Page::Addressing => (
                "Addressing".into(),
                "Changes can lock you out, so you get 20 seconds to keep them".into(),
            ),
            Page::Keep => (
                "Keep these settings?".into(),
                format!(
                    "Going back to the old settings in {} seconds",
                    self.keep_left.max(0.0).ceil() as u32
                ),
            ),
            Page::Test => (
                "Test connection".into(),
                summary(&self.state, self.snap.as_ref()),
            ),
        }
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        p.gradient(lay.full, 0.0, INK, Color::hex(0x161f33), 160.0);
        p.radial(
            Rect::new(-200.0, 200.0, 1500.0, 1100.0),
            0.0,
            Color::hex(0x2f6b7a).alpha(0.26),
            Color::hex(0x2f6b7a).alpha(0.0),
        );
        p.snapshot_backdrop();
        self.hits.begin();
        let e = self.appear.value();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 36.0);
        ui::clock(p, &st.wall, &lay);
        if let Some(entry) = &self.entry {
            let (title, line, color) = self.entry_text(entry);
            osk::paint_entry(
                st,
                p,
                &mut self.hits,
                &lay,
                &osk::EntryPaint {
                    kb: &entry.kb,
                    keys: &self.keys,
                    time: self.t,
                    reduced: env.settings.reduced,
                    title: &title,
                    line: &line,
                    line_color: color,
                },
            );
        } else {
            self.paint_list(p, env);
        }
        p.pop_transform();
        p.pop_alpha();
    }

    pub(super) fn entry_text(&self, e: &Entry) -> (String, String, Color) {
        let (title, line) = match &e.kind {
            EntryKind::Password { ssid, hidden } => (
                format!("Password for {ssid}"),
                if *hidden {
                    "Leave it empty for an open network".to_string()
                } else {
                    "Use Show to check what you typed".to_string()
                },
            ),
            EntryKind::HiddenName => ("Network name".into(), "Type the name exactly".into()),
            EntryKind::Field(i) => (
                FIELD_LABELS[*i].to_string(),
                "For example 192.168.1.50".to_string(),
            ),
            EntryKind::Hostname => (
                "Device name".into(),
                "Letters, digits and hyphens, 1 to 63 characters".into(),
            ),
        };
        match &e.notice {
            Some(n) => (title, n.clone(), Color::hex(ERROR)),
            None => (title, line, txt(0.7)),
        }
    }

    pub(super) fn paint_list(&mut self, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w().min(1500.0);
        let (title, sub) = self.heading();
        p.text(
            x,
            130.0 + dy,
            &title,
            TextStyle::new(52.0, 700, txt(1.0)).width(w).lines(1),
        );
        p.text(
            x,
            198.0 + dy,
            &sub,
            TextStyle::new(28.0, 400, txt(0.7)).width(w).lines(1),
        );
        let mut top = 262.0 + dy;
        let status = self.status_line();
        if let Some((text, bad)) = status {
            let panel = Rect::new(x, top, w, 68.0);
            ui::glass(p, panel, 30.0, 0.3);
            let c = if bad { Color::hex(ERROR) } else { txt(0.9) };
            p.text(
                x + 40.0,
                top + 16.0,
                &text,
                TextStyle::new(28.0, 500, c).width(w - 80.0).lines(1),
            );
            top += 84.0;
        }
        let rows = self.rows();
        let room = lay.h - top - 110.0;
        self.visible = ((room / ROW_PITCH).floor() as usize).clamp(3, 14);
        let sel = self.sel.min(rows.len().saturating_sub(1));
        let spec = tv_core::scroll::ScrollSpec::new(rows.len() as f32, self.visible as f32, crate::ui::scroll_anchor());
        let target = tv_core::scroll::scroll_target(&spec, sel as f32, 1.0).round();
        let first = self
            .hits
            .follow_rows(target, rows.len(), self.visible, env.settings.reduced)
            .round()
            .max(0.0) as usize;
        let first = first.min(rows.len().saturating_sub(self.visible));
        let shown = rows.len().min(self.visible);
        let panel = Rect::new(x, top, w, shown as f32 * ROW_PITCH + 12.0);
        ui::glass(p, panel, 40.0, 0.25);
        p.push_clip(panel);
        for (n, r) in rows.iter().enumerate().skip(first).take(self.visible) {
            let y = panel.y + 12.0 + (n - first) as f32 * ROW_PITCH;
            let rect = Rect::new(panel.x + 12.0, y, panel.w - 24.0, ROW_H);
            let focused = n == sel && r.act.is_some();
            if r.act.is_some() {
                self.hits.item(rect, Some(panel), n, 0);
            }
            if focused {
                if !env.settings.reduced {
                    p.glow(rect, 36.0, 40.0, paper(0.22));
                }
                p.fill(rect, 36.0, paper(0.96));
                if ui::high_contrast() {
                    p.ring(rect.inflate(5.0), 40.0, 5.0, Color::WHITE);
                }
            }
            let main = if focused { INK } else { txt(0.92) };
            let dim = if r.error {
                if focused {
                    Color::hex(0xb02a1a)
                } else {
                    Color::hex(ERROR)
                }
            } else if focused {
                INK.alpha(0.7)
            } else {
                txt(0.6)
            };
            let tx = rect.x + 36.0;
            let value_w = if r.value.is_empty() { 0.0 } else { 360.0 };
            let text_w = (rect.right() - tx - 36.0 - value_w - 24.0).max(160.0);
            let two = !r.detail.is_empty();
            let ty = if two {
                y + 10.0
            } else {
                y + (ROW_H - 34.0 * 1.25) * 0.5
            };
            p.text(
                tx,
                ty,
                &r.title,
                TextStyle::new(34.0, 700, main).width(text_w).lines(1),
            );
            if two {
                p.text(
                    tx,
                    y + 54.0,
                    &r.detail,
                    TextStyle::new(24.0, 400, dim).width(text_w).lines(1),
                );
            }
            if !r.value.is_empty() {
                let vc = if r.error && r.act.is_none() {
                    Color::hex(ERROR)
                } else {
                    main
                };
                p.text(
                    rect.right() - 36.0 - value_w,
                    y + (ROW_H - 30.0 * 1.25) * 0.5,
                    &r.value,
                    TextStyle::new(30.0, 700, vc)
                        .width(value_w)
                        .align(TextAlign::Right)
                        .lines(1),
                );
            }
        }
        p.pop_clip();
    }

    pub(super) fn status_line(&self) -> Option<(String, bool)> {
        if let Some(w) = &self.waiting {
            let dots = ".".repeat(1 + (self.t * 2.0) as usize % 3);
            return Some((format!("{}{dots}", w.what), false));
        }
        self.message.clone()
    }
}
