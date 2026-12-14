use super::*;

impl SourceUi {
    pub(super) fn paint_pick(&mut self, ed: &Editor, st: &mut Canvas, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w().min(1700.0);
        self.paint_heading(ed, p, x, w, dy);
        let cols = ed.pick_columns();
        let items = ed.pick_items();
        let detected = ed.detected().len();
        let selected = ed.selected();
        let top = 262.0 + dy;
        let bottom = lay.h - 60.0;
        let label_h = 56.0;
        let row_h = CARD_H + CARD_GAP;
        let det_rows = detected.div_ceil(cols);
        let type_rows = (items.len() - detected).div_ceil(cols);
        let summary = if ed.is_detecting() {
            Vec::new()
        } else {
            ed.search_summary()
        };
        let sum_h = summary.len() as f32 * 34.0 + if summary.is_empty() { 0.0 } else { 12.0 };
        let det_block = if detected > 0 {
            label_h + sum_h + det_rows as f32 * row_h
        } else if ed.is_detecting() || !summary.is_empty() {
            label_h + sum_h
        } else {
            0.0
        };
        let place = |i: usize| -> Rect {
            if i < detected {
                Rect::new(
                    x + (i % cols) as f32 * (CARD_W + CARD_GAP),
                    top + label_h + sum_h + (i / cols) as f32 * row_h,
                    CARD_W,
                    CARD_H,
                )
            } else {
                let k = i - detected;
                Rect::new(
                    x + (k % cols) as f32 * (CARD_W + CARD_GAP),
                    top + det_block + label_h + (k / cols) as f32 * row_h,
                    CARD_W,
                    CARD_H,
                )
            }
        };
        let total_bottom = top + det_block + label_h + type_rows as f32 * row_h;
        let sel_rect = place(selected.min(items.len().saturating_sub(1)));
        let followed = if sel_rect.bottom() > bottom {
            (sel_rect.bottom() - bottom).min((total_bottom - bottom).max(0.0))
        } else {
            0.0
        };
        let shift = if self.hits.held() {
            self.pick_shift.min((total_bottom - bottom).max(0.0))
        } else {
            followed
        };
        self.pick_shift = shift;
        let view = Rect::new(0.0, top - 8.0, lay.w, bottom - top + 8.0);
        p.push_clip(view);
        if detected > 0 || ed.is_detecting() || !summary.is_empty() {
            let ly = top - shift;
            let label = if ed.is_detecting() {
                ed.search_status()
            } else if detected > 0 {
                "Found on your network".to_string()
            } else {
                "Nothing usable found on your network".to_string()
            };
            p.text(
                x,
                ly,
                &label,
                TextStyle::new(30.0, 700, txt(0.8))
                    .width(w - 120.0)
                    .lines(1),
            );
            for (i, line) in summary.iter().enumerate() {
                p.text(
                    x,
                    ly + label_h - 6.0 + i as f32 * 34.0,
                    line,
                    TextStyle::new(24.0, 400, txt(0.62)).width(w).lines(1),
                );
            }
            if ed.is_detecting() {
                let bar = Rect::new(x + w - 100.0, ly + 14.0, 100.0, 8.0);
                p.fill(bar, 4.0, paper(0.12));
                let sweep = if env.settings.reduced {
                    0.4
                } else {
                    (self.t * 0.8).rem_euclid(1.0)
                };
                p.push_clip(bar);
                p.fill(
                    Rect::new(bar.x - 40.0 + (bar.w + 40.0) * sweep, bar.y, 40.0, bar.h),
                    4.0,
                    paper(0.85),
                );
                p.pop_clip();
            }
        }
        let ty = top + det_block - shift;
        p.text(
            x,
            ty,
            if detected > 0 || ed.is_detecting() || !summary.is_empty() {
                "Or pick a kind of source"
            } else {
                "Pick a kind of source"
            },
            TextStyle::new(30.0, 700, txt(0.8)).width(w).lines(1),
        );
        for (i, item) in items.iter().enumerate() {
            let mut r = place(i);
            r.y -= shift;
            if r.bottom() < view.y || r.y > view.bottom() {
                continue;
            }
            self.hits.item(r, Some(view), i, 0);
            let focused = i == selected;
            self.draw_pick_entry(ed, st, p, r, *item, focused, env.settings.reduced);
        }
        p.pop_clip();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_pick_entry(
        &self,
        ed: &Editor,
        st: &mut Canvas,
        p: &mut Painter,
        r: Rect,
        item: tv_core::sources::editor::PickItem,
        focused: bool,
        reduced: bool,
    ) {
        use tv_core::sources::editor::PickItem;
        let (icon, title, sub, note) = match item {
            PickItem::Detected(i) => {
                let d = &ed.detected()[i];
                (
                    Some(d.icon),
                    d.found.label.clone(),
                    d.found.detail.clone(),
                    d.kind_title.to_string(),
                )
            }
            PickItem::Type(i) => {
                let t = &ed.types()[i];
                (
                    Some(t.icon),
                    t.title.to_string(),
                    String::new(),
                    t.description.to_string(),
                )
            }
            PickItem::Address => (
                Some("network"),
                ADDRESS_TITLE.to_string(),
                String::new(),
                "Type the host of a server the search did not find".to_string(),
            ),
            PickItem::Skip => (
                None,
                "Skip for now".to_string(),
                String::new(),
                "Go to Home and add a source later in Settings".to_string(),
            ),
        };
        let detected = matches!(item, PickItem::Detected(_));
        let lit = if focused {
            let glow = if reduced { 0.0 } else { 40.0 };
            let lit = glass_bench_ui::pill_focus(p, &ui::skin(), r, 36.0, 1.0, 0.25, glow) > 0.0;
            if ui::high_contrast() {
                p.ring(r.inflate(5.0), 40.0, 5.0, Hue::FocusRing.color());
            }
            lit
        } else {
            ui::glass(p, r, 36.0, 0.25);
            false
        };
        let main = if lit { ink() } else { txt(0.95) };
        let dim = if lit { ink().alpha(0.7) } else { txt(0.62) };
        let badge = Rect::new(r.x + 24.0, r.y + 22.0, 72.0, 72.0);
        match icon {
            Some(k) => {
                let device = match item {
                    PickItem::Detected(i) => ed.detected()[i].found.values.get("icon_url"),
                    _ => None,
                };
                let ready = device.and_then(|u| st.icon_for(u));
                match ready {
                    Some(r) => {
                        let uv = crate::ui::cover_uv(r.size, 1.0, (0.5, 0.5));
                        p.image(r.tex, badge, badge.h * 0.28, uv, Hue::Image.color().alpha(r.fade));
                    }
                    None => crate::glyphs::icon_badge(p, badge, k),
                }
            }
            None => crate::glyphs::skip_glyph(p, badge, main),
        }
        let tx = badge.right() + 20.0;
        let tw = r.right() - tx - 24.0;
        p.text(
            tx,
            r.y + 22.0,
            &title,
            TextStyle::new(32.0, 700, main).width(tw).lines(1),
        );
        if !sub.is_empty() {
            p.text(
                tx,
                r.y + 62.0,
                &sub,
                TextStyle::new(24.0, 400, dim).width(tw).lines(1),
            );
        }
        if detected {
            let pill = Rect::new(
                r.right() - 24.0 - 150.0,
                r.y + r.h - 24.0 - 48.0,
                150.0,
                48.0,
            );
            p.fill(pill, 24.0, if lit { ink() } else { paper(0.16) });
            p.text(
                pill.x,
                pill.y + (48.0 - 26.0 * 1.25) * 0.5,
                "Connect",
                TextStyle::new(26.0, 700, if lit { paper(0.96) } else { txt(0.95) })
                    .width(pill.w)
                    .align(TextAlign::Center)
                    .lines(1),
            );
            p.text(
                r.x + 24.0,
                r.y + r.h - 24.0 - 34.0,
                &note,
                TextStyle::new(24.0, 400, dim)
                    .width(r.w - 48.0 - 170.0)
                    .lines(1),
            );
        } else {
            p.text(
                r.x + 24.0,
                r.y + 106.0,
                &note,
                TextStyle::new(24.0, 400, dim).width(r.w - 48.0).lines(2),
            );
        }
    }

    pub(super) fn paint_heading(&self, ed: &Editor, p: &mut Painter, x: f32, w: f32, dy: f32) {
        let (title, sub) = self.title(ed);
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
    }

    pub(super) fn draw_source_page(&mut self, ed: &Editor, _st: &mut Canvas, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w().min(1500.0);
        self.paint_heading(ed, p, x, w, dy);
        let mut top = 262.0 + dy;
        let status = self.status_lines(ed);
        if !status.is_empty() {
            let h = 28.0 + status.len() as f32 * 40.0;
            let panel = Rect::new(x, top, w, h);
            ui::glass(p, panel, 32.0, 0.3);
            for (i, (line, bad)) in status.iter().enumerate() {
                let c = if *bad { Hue::Error.color() } else { txt(0.9) };
                p.text(
                    x + 40.0,
                    top + 16.0 + i as f32 * 40.0,
                    line,
                    TextStyle::new(28.0, 500, c).width(w - 80.0).lines(1),
                );
            }
            top += h + 16.0;
        }
        let rows = self.rows(ed);
        let room = lay.h - top - 110.0;
        self.visible = ((room / ROW_PITCH).floor() as usize).clamp(3, 14);
        let shown = rows.len().min(self.visible);
        if let Stage::QuickConnect { code, .. } = &ed.stage {
            self.paint_code(p, x, top, w, code.as_deref());
            top += 200.0;
        }
        if let Stage::Working { .. } = &ed.stage {
            self.paint_working(p, x, top, w, env.settings.reduced);
            return;
        }
        let panel = Rect::new(x, top, w, shown as f32 * ROW_PITCH + 12.0);
        let flow: Vec<FlowRow> = rows
            .iter()
            .map(|r| FlowRow {
                title: &r.title,
                detail: &r.detail,
                value: &r.value,
                error: r.error,
                icon: r.icon,
                signal: None,
                selectable: true,
            })
            .collect();
        let offset = self.hits.row_offset();
        let sel = self.sel.target.round().max(0.0) as usize;
        self.flow
            .paint(p, &mut self.hits, panel, &flow, offset, sel, env.settings.reduced);
    }

    pub(super) fn paint_code(&self, p: &mut Painter, x: f32, top: f32, w: f32, code: Option<&str>) {
        let panel = Rect::new(x, top, w, 170.0);
        ui::glass(p, panel, 40.0, 0.3);
        p.text(
            x,
            top + 28.0,
            code.unwrap_or("Asking the server"),
            TextStyle::new(96.0, 700, txt(1.0))
                .width(w)
                .align(TextAlign::Center)
                .lines(1),
        );
    }

    pub(super) fn paint_working(&self, p: &mut Painter, x: f32, top: f32, w: f32, reduced: bool) {
        let panel = Rect::new(x, top, w, 160.0);
        ui::glass(p, panel, 40.0, 0.25);
        let n = 3;
        for i in 0..n {
            let phase = if reduced {
                0.6
            } else {
                0.5 + 0.5 * (self.t * 4.0 - i as f32 * 0.9).sin()
            };
            p.fill(
                Rect::new(
                    panel.x + panel.w * 0.5 - 60.0 + i as f32 * 50.0,
                    panel.y + 64.0,
                    28.0,
                    28.0,
                ),
                14.0,
                paper(0.25 + 0.7 * phase),
            );
        }
    }

    pub(super) fn keyboard_stage(
        &mut self,
        ed: &Editor,
        st: &mut Canvas,
        p: &mut Painter,
        env: &Env,
    ) {
        let Some(kb) = ed.keyboard() else {
            return;
        };
        let lay = env.layout;
        let notice = match &ed.stage {
            Stage::Keyboard { notice, .. } => notice.clone(),
            _ => None,
        };
        let (title, sub) = self.title(ed);
        let (line, line_color) = match &notice {
            Some(n) => (n.clone(), Hue::Error.color()),
            None => (sub, txt(0.7)),
        };
        osk::paint_entry(
            st,
            p,
            &mut self.hits,
            &lay,
            &osk::EntryPaint {
                kb,
                keys: &self.keys,
                time: self.t,
                reduced: env.settings.reduced,
                title: &title,
                line: &line,
                line_color,
            },
        );
    }
}
