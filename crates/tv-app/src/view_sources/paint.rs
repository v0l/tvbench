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
        let shift = if sel_rect.bottom() > bottom {
            (sel_rect.bottom() - bottom).min((total_bottom - bottom).max(0.0))
        } else {
            0.0
        };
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
            self.paint_card(ed, st, p, r, *item, focused, env.settings.reduced);
        }
        p.pop_clip();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_card(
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
        if focused {
            if !reduced {
                p.glow(r, 36.0, 40.0, paper(0.22));
            }
            p.fill(r, 36.0, paper(0.96));
            if ui::high_contrast() {
                p.ring(r.inflate(5.0), 40.0, 5.0, Color::WHITE);
            }
        } else {
            ui::glass(p, r, 36.0, 0.25);
        }
        let main = if focused { INK } else { txt(0.95) };
        let dim = if focused { INK.alpha(0.7) } else { txt(0.62) };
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
                        p.image(r.tex, badge, badge.h * 0.28, uv, Color::WHITE.alpha(r.fade));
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
            p.fill(pill, 24.0, if focused { INK } else { paper(0.16) });
            p.text(
                pill.x,
                pill.y + (48.0 - 26.0 * 1.25) * 0.5,
                "Connect",
                TextStyle::new(26.0, 700, if focused { paper(0.96) } else { txt(0.95) })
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

    pub(super) fn paint_list(&mut self, ed: &Editor, _st: &mut Canvas, p: &mut Painter, env: &Env) {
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
                let c = if *bad { Color::hex(ERROR) } else { txt(0.9) };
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
        ui::glass(p, panel, 40.0, 0.25);
        p.push_clip(panel);
        let scroll = self.scroll.offset();
        let sel = self.sel.value;
        let row_y = |i: f32| panel.y + 12.0 + (i - scroll) * ROW_PITCH;
        let pill = Rect::new(panel.x + 12.0, row_y(sel), panel.w - 24.0, ROW_H);
        if !env.settings.reduced {
            p.glow(pill, 36.0, 40.0, paper(0.22));
        }
        p.fill(pill, 36.0, paper(0.96));
        if ui::high_contrast() {
            p.ring(pill.inflate(5.0), 40.0, 5.0, Color::WHITE);
        }
        for (i, row) in rows.iter().enumerate() {
            let y = row_y(i as f32);
            if y < panel.y - ROW_PITCH || y > panel.bottom() {
                continue;
            }
            self.hits.item(
                Rect::new(panel.x + 12.0, y, panel.w - 24.0, ROW_H),
                Some(panel),
                i,
                0,
            );
            let f = (1.0 - (i as f32 - sel).abs()).clamp(0.0, 1.0);
            let color = txt(0.92).mix(INK, f);
            let sub = if row.error {
                Color::hex(ERROR).mix(Color::hex(0xb02a1a), f)
            } else {
                txt(0.6).mix(INK.alpha(0.7), f)
            };
            let mut tx = panel.x + 48.0;
            if let Some(icon) = row.icon {
                icon_badge(p, Rect::new(tx - 12.0, y + 14.0, 64.0, 64.0), icon);
                tx += 80.0;
            }
            let value_w = if row.value.is_empty() { 0.0 } else { 320.0 };
            let text_w = (panel.right() - tx - 48.0 - value_w - 24.0).max(160.0);
            let two = !row.detail.is_empty();
            let ty = if two {
                y + 10.0
            } else {
                y + (ROW_H - 34.0 * 1.25) * 0.5
            };
            p.text(
                tx,
                ty,
                &row.title,
                TextStyle::new(34.0, 700, color).width(text_w).lines(1),
            );
            if two {
                p.text(
                    tx,
                    y + 54.0,
                    &row.detail,
                    TextStyle::new(24.0, 400, sub).width(text_w).lines(1),
                );
            }
            if !row.value.is_empty() {
                p.text(
                    panel.right() - 48.0 - value_w,
                    y + (ROW_H - 30.0 * 1.25) * 0.5,
                    &row.value,
                    TextStyle::new(30.0, 700, color)
                        .width(value_w)
                        .align(TextAlign::Right)
                        .lines(1),
                );
            }
        }
        p.pop_clip();
        if rows.len() > self.visible {
            let track = Rect::new(panel.right() - 14.0, panel.y + 24.0, 5.0, panel.h - 48.0);
            p.fill(track, 2.5, paper(0.12));
            let frac = self.visible as f32 / rows.len() as f32;
            let pos = scroll / (rows.len() - self.visible).max(1) as f32;
            let knob_h = track.h * frac;
            p.fill(
                Rect::new(
                    track.x,
                    track.y + (track.h - knob_h) * pos.clamp(0.0, 1.0),
                    5.0,
                    knob_h,
                ),
                2.5,
                paper(0.6),
            );
        }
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

    pub(super) fn paint_keyboard(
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
        let dy = lay.vshift();
        let x = lay.col_x();
        let notice = match &ed.stage {
            Stage::Keyboard { notice, .. } => notice.clone(),
            _ => None,
        };
        let (title, sub) = self.title(ed);
        p.text(
            x,
            110.0 + dy,
            &title,
            TextStyle::new(52.0, 700, txt(1.0))
                .width(lay.col_w().min(1080.0))
                .lines(1),
        );
        let (line, color) = match &notice {
            Some(n) => (n.clone(), Color::hex(ERROR)),
            None => (sub, txt(0.7)),
        };
        p.text(
            x,
            178.0 + dy,
            &line,
            TextStyle::new(26.0, 400, color).width(lay.col_w()).lines(1),
        );
        let field = Rect::new(x, 232.0 + dy, 1068.0f32.min(lay.col_w()), 104.0);
        ui::glass(p, field, 52.0, 0.28);
        let geom = crate::text_widget::paint(
            st,
            p,
            field,
            &kb.field,
            &crate::text_widget::FieldLook {
                size: 44.0,
                pad: 44.0,
                focused: true,
                time: self.t,
                reduced: env.settings.reduced,
                placeholder: "Start typing",
            },
        );
        self.hits.set_field(geom);
        let keys_y = 372.0 + dy;
        let cols = tv_core::setup::keyboard::COLS;
        let letter_rows = if osk::system_keyboard() {
            0
        } else {
            tv_core::setup::keyboard::ROWS.len()
        };
        for r in 0..letter_rows {
            for c in 0..cols {
                let Some(cell) = kb.cell(r, c) else { continue };
                let rect = Rect::new(
                    x + c as f32 * (KEY_W + KEY_GAP),
                    keys_y + r as f32 * (KEY_H + KEY_GAP),
                    KEY_W,
                    KEY_H,
                );
                self.hits.item(rect, None, r, c);
                osk::paint_key(p, rect, &kb.label(cell), self.keys.amt(r, c), 36.0, false);
            }
        }
        let ar = tv_core::setup::keyboard::ACTION_ROW;
        let mut kx = x;
        let y = keys_y + ar as f32 * (KEY_H + KEY_GAP) + 8.0;
        for (c, w) in ACTION_W.iter().enumerate() {
            let Some(cell) = kb.cell(ar, c) else { continue };
            let rect = Rect::new(kx, y, *w, KEY_H);
            self.hits.item(rect, None, ar, c);
            let primary = matches!(cell, tv_core::setup::Cell::Done);
            let lit = matches!(cell, tv_core::setup::Cell::Shift) && kb.shift;
            osk::paint_key(
                p,
                rect,
                &kb.label(cell),
                self.keys.amt(ar, c).max(if lit { 0.5 } else { 0.0 }),
                30.0,
                primary,
            );
            kx += w + KEY_GAP;
        }
    }
}
