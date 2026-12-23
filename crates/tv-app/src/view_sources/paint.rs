use super::*;

impl SourceUi {
    pub(super) fn draw_pick(&mut self, ed: &Editor, st: &mut Canvas, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w().min(1700.0);
        let (title, sub) = self.title(ed);
        self.head.paint(
            p,
            Rect::new(x, 130.0 + dy, w, 0.0),
            &title,
            &sub,
            &page_head::Status {
                lines: &[],
                note: None,
            },
        );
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
        let spec = tv_core::scroll::ScrollSpec::new(
            total_bottom - top,
            bottom - top,
            lay.anchor_within(top, bottom - top)
                .max((place(0).center().1 - top) / (bottom - top)),
        );
        let followed = tv_core::scroll::scroll_target(&spec, sel_rect.y - top, sel_rect.h);
        let shift = if self.hits.held() {
            self.pick_shift.min((total_bottom - bottom).max(0.0))
        } else {
            followed
        };
        self.pick_shift = shift;
        let view = Rect::new(0.0, top, lay.w, bottom - top);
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
            ui::text_at(p, (x, ly), &label, (30.0, 700, 0.8), Some(w - 120.0), 1);
            for (i, line) in summary.iter().enumerate() {
                ui::text_at(
                    p,
                    (x, ly + label_h - 6.0 + i as f32 * 34.0),
                    line,
                    (24.0, 400, 0.62),
                    Some(w),
                    1,
                );
            }
            if ed.is_detecting() {
                let bar = Rect::new(x + w - 100.0, ly + 14.0, 100.0, 8.0);
                let look = ui::look();
                look.fill(p, bar, 4.0, glass_bench_ui::Tone::Paper, 0.12);
                let sweep = if env.settings.reduced {
                    0.4
                } else {
                    (self.t * 0.8).rem_euclid(1.0)
                };
                p.push_clip(bar);
                look.fill(
                    p,
                    Rect::new(bar.x - 40.0 + (bar.w + 40.0) * sweep, bar.y, 40.0, bar.h),
                    4.0,
                    glass_bench_ui::Tone::Paper,
                    0.85,
                );
                p.pop_clip();
            }
        }
        let ty = top + det_block - shift;
        ui::text_at(
            p,
            (x, ty),
            if detected > 0 || ed.is_detecting() || !summary.is_empty() {
                "Or pick a kind of source"
            } else {
                "Pick a kind of source"
            },
            (30.0, 700, 0.8),
            Some(w),
            1,
        );
        for (i, item) in items.iter().enumerate() {
            let mut r = place(i);
            r.y -= shift;
            if r.bottom() < view.y || r.y > view.bottom() {
                continue;
            }
            self.hits.item(r, Some(view), i, 0);
            let focused = i == selected;
            self.draw_pick_entry(i, ed, st, p, r, *item, focused, env.settings.reduced);
        }
        p.pop_clip();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_pick_entry(
        &self,
        slot: usize,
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
        let placed = st.pick_cards.show(
            slot,
            p,
            r,
            &crate::pick_cards::PickCard {
                title: &title,
                sub: &sub,
                note: &note,
                connect: detected,
                focused,
            },
            reduced,
        );
        let badge = placed.badge;
        let main = if focused && !ui::pointer_mode() {
            ink()
        } else {
            txt(0.95)
        };
        match icon {
            Some(k) => {
                let device = match item {
                    PickItem::Detected(i) => ed.detected()[i].found.values.get("icon_url"),
                    _ => None,
                };
                let ready = device.and_then(|u| st.icon_for(u));
                match ready {
                    Some(r) => {
                        glass_bench_ui::cover_image(
                            p,
                            glass_bench_ui::CoverLayer {
                                tex: r.tex,
                                size: r.size,
                                fade: r.fade,
                            },
                            badge,
                            badge.h * 0.28,
                            (0.5, 0.5),
                            Hue::Image.color(),
                            1.0,
                        );
                    }
                    None => crate::glyphs::icon_badge(p, badge, k),
                }
            }
            None => crate::glyphs::skip_glyph(p, badge, main),
        }
        if focused && ui::high_contrast() {
            ui::look().ring(p, r.inflate(5.0), 40.0, 5.0, Hue::FocusRing.color());
        }
    }

    pub(super) fn draw_source_page(
        &mut self,
        ed: &Editor,
        st: &mut Canvas,
        p: &mut Painter,
        env: &Env,
    ) {
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w().min(1500.0);
        let (title, sub) = self.title(ed);
        let status = self.status_lines(ed);
        let top = self.head.paint(
            p,
            Rect::new(x, 130.0 + dy, w, 0.0),
            &title,
            &sub,
            &page_head::Status {
                lines: &status,
                note: None,
            },
        );
        let mut top = top;
        let rows = self.rows(ed);
        let room = lay.h - top - 110.0;
        self.visible = ((room / ROW_PITCH).floor() as usize).clamp(3, 14);
        let shown = rows.len().min(self.visible);
        if let Stage::QuickConnect { code, .. } = &ed.stage {
            self.show_code(st, p, x, top, w, code.as_deref());
            top += 200.0;
        }
        if let Stage::Working { .. } = &ed.stage {
            self.busy
                .panel(p, Rect::new(x, top, w, 160.0), env.settings.reduced);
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
        self.flow.show_following(
            p,
            &mut self.hits,
            panel,
            &flow,
            self.sel.target,
            env.settings.reduced,
        );
    }

    pub(super) fn show_code(
        &self,
        st: &mut Canvas,
        p: &mut Painter,
        x: f32,
        top: f32,
        w: f32,
        code: Option<&str>,
    ) {
        st.setup_cards.code(
            p,
            Rect::new(x, top, w, 170.0),
            code.unwrap_or("Asking the server"),
        );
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
        osk::show_entry(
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
