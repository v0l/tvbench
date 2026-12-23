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
                    "Going back to the old settings in {}",
                    tv_core::count::counted(self.keep_left.max(0.0).ceil() as u32, "second")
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
        ui::backdrop(
            p,
            lay.full,
            Hue::WashBlue,
            &[ui::Glow {
                rect: Rect::new(-200.0, 200.0, 1500.0, 1100.0),
                hue: Hue::GlowTeal,
            }],
        );
        self.hits.begin();
        let e = self.appear.value();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 36.0);
        ui::clock(p, &st.wall, &lay);
        if let Some(entry) = &self.entry {
            let (title, line, color) = self.entry_text(entry);
            osk::show_entry(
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
            self.draw_network_page(p, env);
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
            Some(n) => (title, n.clone(), Hue::Error.color()),
            None => (title, line, txt(0.7)),
        }
    }

    pub(super) fn draw_network_page(&mut self, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w().min(1500.0);
        let (title, sub) = self.heading();
        let status: Vec<(String, bool)> = self.status_line().into_iter().collect();
        let top = self.head.paint(
            p,
            Rect::new(x, 130.0 + dy, w, 0.0),
            &title,
            &sub,
            &crate::page_head::Status {
                lines: &status,
                note: None,
            },
        );
        let rows = self.rows();
        let room = lay.h - top - 110.0;
        self.visible = ((room / ROW_PITCH).floor() as usize).clamp(3, 14);
        let sel = self.sel.min(rows.len().saturating_sub(1));
        let spec = tv_core::scroll::ScrollSpec::new(
            rows.len() as f32,
            self.visible as f32,
            crate::ui::scroll_anchor(),
        );
        let target = tv_core::scroll::scroll_target(&spec, sel as f32, 1.0).round();
        let first = self
            .hits
            .follow_rows(target, rows.len(), self.visible, env.settings.reduced)
            .round()
            .max(0.0) as usize;
        let first = first.min(rows.len().saturating_sub(self.visible));
        let shown = rows.len().min(self.visible);
        let panel = Rect::new(x, top, w, shown as f32 * ROW_PITCH + 12.0);
        let flow: Vec<crate::flow_list::FlowRow> = rows
            .iter()
            .map(|r| crate::flow_list::FlowRow {
                title: &r.title,
                detail: &r.detail,
                value: &r.value,
                error: r.error,
                icon: None,
                signal: None,
                selectable: r.act.is_some(),
            })
            .collect();
        self.flow.paint(
            p,
            &mut self.hits,
            panel,
            &flow,
            crate::flow_list::FlowState {
                scroll: first as f32,
                sel,
                reduced: env.settings.reduced,
            },
        );
    }

    pub(super) fn status_line(&self) -> Option<(String, bool)> {
        if let Some(w) = &self.waiting {
            let dots = ".".repeat(1 + (self.t * 2.0) as usize % 3);
            return Some((format!("{}{dots}", w.what), false));
        }
        self.message.clone()
    }
}
