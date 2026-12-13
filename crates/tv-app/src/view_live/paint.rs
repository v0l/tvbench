use super::*;

impl LiveView {
    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        self.fit(&lay);
        self.follow_focus();
        crate::panel::paint_backdrop(p, env);
        self.hits.begin();
        self.draw_group_chips(st, p, env);
        self.paint_status(p);
        if self.loading {
            ui::message(p, self.geo.x + 36.0, self.geo.area.y + 24.0, "Loading channels", "");
            let a = self.geo.area;
            let top = a.y + 24.0 + 72.0;
            let rows = Rect::new(self.geo.x + 36.0, top, self.geo.w - 72.0, (a.bottom() - top).max(0.0));
            glass_bench_ui::skeleton_column(
                p,
                &ui::skin_reduced(env.settings.reduced),
                rows,
                self.geo.row_h,
                self.geo.gap,
                st.clock,
            );
        } else if self.model.count() == 0 {
            let hint = if self.model.channel_count() == 0 {
                "Scan for channels in Settings, Live TV"
            } else {
                "No channels in this group"
            };
            ui::message(p, self.geo.x + 36.0, self.geo.area.y + 24.0, "Nothing here yet.", hint);
        } else if self.panel.is_some() {
            self.paint_panel(st, p);
        } else if self.programmes_row.is_some() {
            self.paint_programmes(st, p);
        } else if self.list_mode() {
            self.draw_channel_list(st, p);
        } else {
            self.paint_grid(st, p);
        }
        self.draw_typed_number(st, p);
    }

    pub(super) fn draw_group_chips(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let g = self.geo;
        let skin = ui::skin();
        let n = self.chip_count();
        let labels: Vec<String> = (0..n).map(|i| self.chip_label(i)).collect();
        let segments: Vec<Segment> = labels.iter().map(|l| Segment::new(l)).collect();
        let selected = self
            .model
            .groups_present()
            .iter()
            .position(|x| *x == self.model.group())
            .unwrap_or(0);
        let reduced = env.settings.reduced;
        let stale = self.chip_state.as_ref().is_none_or(|s| s.len() != n);
        if stale {
            let theme = skin.theme.with_reduced_motion(reduced);
            self.chip_state = Some(SegmentedState::new(&theme, n, selected));
        }
        let cfg = SegmentedConfig {
            overflow: Overflow::Scroll,
            track: false,
            ..Default::default()
        };
        let area = Rect::new(g.x, g.chips_y, g.w, skin.theme.segmented.height);
        let measures = measure_segments(&mut st.r, &skin, &segments, &cfg);
        let layout = layout_segments(&skin.theme.segmented, &measures, area, &cfg);
        let show_focus = self.chips_focus && self.focus_visible;
        let Some(state) = self.chip_state.as_mut() else {
            return;
        };
        state.set_selected(selected);
        state.sync_focus(show_focus.then_some(self.chip));
        state.fit(&layout);
        let offset = state.offset();
        let band = layout.viewport.inflate(2.0);
        self.chip_band = band;
        self.chip_draws = layout
            .rects
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let r = r.translate(-offset, 0.0);
                let whole = r.x >= layout.viewport.x - 0.5
                    && r.right() <= layout.viewport.right() + 0.5;
                (i, r, whole)
            })
            .collect();
        for (i, r, whole) in &self.chip_draws {
            if *whole {
                self.hits.item(*r, Some(band), 0, *i);
            }
        }
        segmented_control(p, &skin, &segments, &layout, state);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_play_button(
        &self,
        st: &mut Stage,
        p: &mut Painter,
        r: Rect,
        label: &str,
        size: f32,
        on: bool,
        focused: bool,
    ) {
        if focused {
            let lit = ui::keyboard_lit(true);
            p.fill(r, r.h * 0.5, paper(ui::pill_alpha(0.10, true)));
            p.text(
                r.x + size * 0.55,
                r.y + (r.h - size * 1.25) * 0.5,
                label,
                TextStyle::new(size, 700, if lit { ui::INK } else { txt(0.95) })
                    .width(r.w)
                    .lines(1),
            );
            return;
        }
        ui::pill(st, p, r.x, r.y, r.h, label, on);
    }

    pub(super) fn paint_status(&mut self, p: &mut Painter) {
        let g = self.geo;
        let text = if !self.status.is_empty() {
            self.status.clone()
        } else if self.loading {
            "Loading channels".to_string()
        } else if let Some(row) = self.programmes_row {
            self.model
                .channel(row)
                .map(|c| format!("{} {}", c.number, c.name))
                .unwrap_or_default()
        } else if !self.guide_line.is_empty() {
            format!("{} channels, {}", self.model.count(), self.guide_line)
        } else {
            format!("{} channels", self.model.count())
        };
        let w = if self.list_mode() { g.w } else { g.ch_w };
        p.text(
            g.x + 6.0,
            g.header_y + 6.0,
            &text,
            TextStyle::new(22.0, 500, txt(0.7)).width(w).lines(1),
        );
    }

    pub(super) fn paint_grid(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let now = self.now;
        lp::paint_time_header(p, &self.model, &g);
        let range = self.visible_range();
        self.frame_rows = range.len();
        let off = self.scroll.offset();
        let metrics = self.metrics();
        let area = g.area;
        p.push_clip(area);
        let focus_row = self.model.focus_row();
        let focus_time = self.model.focus_time();
        let focus_on = !self.chips_focus && self.focus_visible;
        for idx in range {
            let rect = metrics.row_rect(area, idx, off);
            let Some(c) = self.model.channel(idx) else {
                continue;
            };
            let row_focus = idx == focus_row;
            let look = RowLook {
                focused: row_focus,
                focus_visible: focus_on,
                now,
                pending: self.guide_busy,
            };
            let chan_rect = Rect::new(g.x, rect.y, g.ch_w, g.row_h);
            lp::paint_channel_cell(p, chan_rect, area, c, &look);
            lp::paint_logo(st, p, lp::logo_rect_grid(chan_rect), c);
            self.hits.item(chan_rect, Some(area), idx + 1, 0);
            for (bi, b) in self.model.blocks(idx).iter().enumerate() {
                let br = lp::block_rect(&self.model, &g, rect.y, b);
                let focused = row_focus
                    && !self.name_focus
                    && focus_time >= b.start
                    && focus_time < b.end;
                lp::paint_block(p, br, area, c, b, &look, focused);
                self.hits.item(br, Some(area), idx + 1, bi + 1);
            }
        }
        p.pop_clip();
        let rows_bottom = metrics
            .row_rect(area, self.model.count().saturating_sub(1), off)
            .bottom();
        lp::paint_now_line(p, &self.model, &g, rows_bottom);
        if let Some(d) = g.detail {
            let channel = self.model.focused_channel();
            let event = self.model.focused_event();
            lp::paint_detail(
                st,
                p,
                d,
                &DetailLook {
                    channel,
                    event,
                    now,
                    signal: self.signal,
                    pending: self.guide_busy,
                },
            );
        }
    }

    pub(super) fn paint_panel(&mut self, st: &mut Stage, p: &mut Painter) {
        let Some(panel) = self.panel.clone() else {
            return;
        };
        let Some(c) = self.model.channel(panel.row) else {
            return;
        };
        let Some(e) = c.events.get(panel.event) else {
            return;
        };
        let g = self.geo;
        let w = (g.w * 0.6).clamp(420.0, 900.0).min(g.w);
        let h = 360.0;
        let r = Rect::new(g.x + (g.w - w) * 0.5, g.area.y + 20.0, w, h);
        self.hits.item(r, None, 0, 99);
        ui::glass(p, r, 36.0, 0.8);
        let pad = 32.0;
        let info = self
            .prog_info
            .as_ref()
            .filter(|(k, _)| *k == (panel.row, panel.event))
            .map(|(_, i)| i.clone());
        let poster_w = 96.0;
        let has_poster = info.as_ref().is_some_and(|i| i.poster_url.is_some());
        let tw_full = w - pad * 2.0;
        let tw = if has_poster { tw_full - poster_w - 20.0 } else { tw_full };
        if let Some(url) = info.as_ref().and_then(|i| i.poster_url.clone()) {
            let pr = Rect::new(r.right() - pad - poster_w, r.y + 22.0, poster_w, poster_w * 1.5);
            let src = crate::images::ImageSource::Url(url);
            st.tex.want(src.clone(), crate::textures::POSTER_SIZE);
            p.fill(pr, 10.0, txt(0.08));
            if let Some(ready) = st.tex.get(&src, crate::textures::POSTER_SIZE) {
                let uv = crate::ui::cover_uv(ready.size, pr.w / pr.h, (0.5, 0.5));
                p.image(ready.tex, pr, 10.0, uv, tv_core::geom::Color::WHITE.alpha(ready.fade));
            }
        }
        p.text(
            r.x + pad,
            r.y + 22.0,
            &e.title,
            TextStyle::new(34.0, 700, txt(1.0)).width(tw).lines(2),
        );
        p.text(
            r.x + pad,
            r.y + 100.0,
            &format!(
                "{} {}, {} to {}, {}",
                c.number,
                c.name,
                crate::live::local_hm(e.start),
                crate::live::local_hm(e.end),
                crate::live::duration_text(e.end - e.start)
            ),
            TextStyle::new(22.0, 500, txt(0.8)).width(tw).lines(1),
        );
        let desc = if e.description.is_empty() {
            "No description in the guide"
        } else {
            e.description.as_str()
        };
        let tags: Vec<&str> = [e.genre.as_str(), e.rating.as_str()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect();
        let mut y = r.y + 140.0;
        if !tags.is_empty() {
            p.text(
                r.x + pad,
                y,
                &tags.join("   "),
                TextStyle::new(20.0, 700, txt(0.9)).width(tw).lines(1),
            );
            y += 34.0;
        }
        p.text(
            r.x + pad,
            y,
            desc,
            TextStyle::new(21.0, 400, txt(0.75)).width(tw).lines(3).leading(1.2),
        );
        if let Some(i) = &info
            && !i.cast.is_empty()
        {
            let names: Vec<&str> = i.cast.iter().take(4).map(String::as_str).collect();
            p.text(
                r.x + pad,
                y + 82.0,
                &format!("With {}", names.join(", ")),
                TextStyle::new(20.0, 500, txt(0.7)).width(tw_full).lines(1),
            );
        }
        let label = "Play channel now";
        let size = 24.0;
        let bw = glass_bench_ui::pill_width(&mut st.r, &ui::skin(), label, size);
        let bh = (size / 0.55_f32).round();
        let b = Rect::new(r.x + pad, r.bottom() - pad - bh, bw, bh);
        self.hits.item(b, None, 0, 98);
        self.draw_play_button(st, p, b, label, size, false, self.focus_visible);
    }

    pub(super) fn draw_channel_list(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let range = self.visible_range();
        self.frame_rows = range.len();
        let off = self.scroll.offset();
        let metrics = self.metrics();
        let area = g.area;
        let focus_row = self.model.focus_row();
        let focus_on = !self.chips_focus && self.focus_visible;
        p.push_clip(area);
        for idx in range {
            let rect = metrics.row_rect(area, idx, off);
            let Some(c) = self.model.channel(idx) else {
                continue;
            };
            lp::draw_channel_row(
                p,
                rect,
                area,
                &ListRowLook {
                    channel: c,
                    now: self.now,
                    focused: idx == focus_row,
                    focus_visible: focus_on,
                    pending: self.guide_busy,
                },
            );
            self.hits.item(rect, Some(area), idx + 1, 0);
            if let Some(c) = self.model.channel(idx) {
                lp::paint_logo(st, p, lp::logo_rect_list(rect), c);
            }
        }
        p.pop_clip();
    }

    pub(super) fn paint_programmes(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let events = self.programme_events();
        let range = self.visible_range();
        self.frame_rows = range.len();
        let off = self.scroll.offset();
        let metrics = self.metrics();
        let area = g.area;
        p.push_clip(area);
        for idx in range {
            let rect = metrics.row_rect(area, idx, off);
            let Some(e) = events.get(idx) else { continue };
            lp::paint_programme_row(
                p,
                rect,
                area,
                e,
                self.now,
                idx == self.prog_sel,
                self.focus_visible && !self.chips_focus,
            );
            self.hits.item(rect, Some(area), idx + 1, 0);
        }
        p.pop_clip();
        if events.is_empty() {
            let (title, hint) = self.empty_text.clone();
            let (title, hint) = if title.is_empty() {
                ("No guide data for this channel".to_string(), "Refresh the guide to read it from the air".to_string())
            } else {
                (title, hint)
            };
            ui::message(p, g.x + 36.0, area.y + 24.0, &title, &hint);
            let label = if self.refresh_job.is_some() {
                "Reading this channel"
            } else {
                "Read this channel now"
            };
            let lit = self.focus_visible && !self.chips_focus;
            ui::pill(st, p, g.x + 36.0, area.y + 180.0, 52.0, label, lit);
        }
    }

    pub(super) fn draw_typed_number(&self, st: &mut Stage, p: &mut Painter) {
        if self.entry.is_empty() {
            return;
        }
        let g = self.geo;
        let style = TextStyle::new(64.0, 800, ui::INK).width(300.0).lines(1);
        let w = st.r.measure_text(&self.entry, &style).width + 80.0;
        let r = Rect::new(g.x + g.w * 0.5 - w * 0.5, g.area.y + 30.0, w, 110.0);
        p.fill(r, 40.0, paper(0.96));
        p.text(r.x + 40.0, r.y + 14.0, &self.entry, style);
    }

    pub fn focused_rect(&self) -> Option<Rect> {
        let (r, c) = self.grid_cell();
        self.hits.rect_of(r, c)
    }

    pub(super) fn focus_cell(&mut self, row: usize, col: usize) -> bool {
        if row == 0 {
            if col >= self.chip_count() {
                return false;
            }
            self.chips_focus = true;
            self.chip = col;
            self.sync_grid();
            return true;
        }
        let idx = row - 1;
        if self.panel.is_some() {
            self.panel = None;
        }
        if self.programmes_row.is_some() {
            if idx >= self.programme_events().len() {
                return false;
            }
            self.prog_sel = idx;
            return true;
        }
        if idx >= self.model.count() {
            return false;
        }
        self.chips_focus = false;
        self.name_focus = col == 0 && !self.list_mode();
        if col == 0 {
            self.model.jump_to_row(idx);
        } else {
            self.model.focus_block_index(idx, col - 1);
        }
        self.sync_grid();
        true
    }

    pub fn grid_cell(&self) -> (usize, usize) {
        let f = self.grid.focus();
        (f.row, f.col)
    }
}
