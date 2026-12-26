use super::*;

impl LiveView {
    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        self.fit(env);
        if self.phone.is_some() {
            self.sync_grid();
            self.paint_phone(st, p, env);
            return;
        }
        self.follow_focus();
        crate::panel::show_backdrop(p, env);
        self.hits.begin();
        self.draw_group_chips(st, p, env, None);
        self.show_status(st, p);
        if self.loading {
            ui::message(
                p,
                self.geo.x + 36.0,
                self.geo.area.y + 24.0,
                "Loading channels",
                "",
            );
            let a = self.geo.area;
            let top = a.y + 24.0 + 72.0;
            let rows = Rect::new(
                self.geo.x + 36.0,
                top,
                self.geo.w - 72.0,
                (a.bottom() - top).max(0.0),
            );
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
            ui::message(
                p,
                self.geo.x + 36.0,
                self.geo.area.y + 24.0,
                "Nothing here yet.",
                hint,
            );
        } else if self.panel.is_some() {
            self.show_panel(st, p);
        } else if self.programmes_row.is_some() {
            self.show_programmes(st, p);
        } else if self.list_mode() {
            self.draw_channel_list(st, p);
        } else {
            self.show_grid(st, p);
        }
        self.draw_typed_number(st, p);
    }

    pub(super) fn draw_group_chips(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        env: &Env,
        phone: Option<f32>,
    ) {
        let g = self.geo;
        let k = phone.unwrap_or(1.0);
        let mut skin = ui::skin();
        if phone.is_some() {
            skin.theme.segmented.height = crate::phone_page::TOUCH;
            skin.theme.segmented.text_size = super::phone::CHIP_TEXT;
            skin.theme.segmented.pad = crate::phone_page::PAD;
            skin.theme.segmented.gap = crate::phone_page::PAD * 0.5;
            skin.theme.segmented.track_pad = 0.0;
        }
        let n = self.chip_count();
        let labels: Vec<String> = (0..n).map(|i| self.chip_label(i)).collect();
        let segments: Vec<Segment> = labels.iter().map(|l| Segment::new(l)).collect();
        let selected = self.selected_chip();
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
        let fitted = (selected, show_focus.then_some(self.chip));
        if phone.is_none() || self.chip_fitted != Some(fitted) {
            state.fit(&layout);
            self.chip_fitted = Some(fitted);
        }
        let offset = state.offset();
        let band = layout.viewport.inflate(2.0);
        self.chip_band = band;
        self.chip_draws = layout
            .rects
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let r = r.translate(-offset, 0.0);
                let whole =
                    r.x >= layout.viewport.x - 0.5 && r.right() <= layout.viewport.right() + 0.5;
                (i, r, whole)
            })
            .collect();
        for (i, r, whole) in &self.chip_draws {
            if *whole {
                let scaled = |r: Rect| Rect::new(r.x * k, r.y * k, r.w * k, r.h * k);
                self.hits.item(scaled(*r), Some(scaled(band)), 0, *i);
            }
        }
        segmented_control(p, &skin, &segments, &layout, state);
        self.chip_layout = Some(layout);
    }

    pub(super) fn show_status(&mut self, st: &mut Stage, p: &mut Painter) {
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
            format!(
                "{}, {}",
                tv_core::count::counted(self.model.count(), "channel"),
                self.guide_line
            )
        } else {
            tv_core::count::counted(self.model.count(), "channel")
        };
        let w = if self.list_mode() { g.w } else { g.ch_w };
        st.live_cards
            .status(p, Rect::new(g.x + 6.0, g.header_y + 6.0, w, 32.0), &text);
    }

    fn row_window(&self, reduced: bool) -> LiveWindow {
        let m = self.metrics();
        let range = self.visible_range();
        LiveWindow {
            first: range.start,
            end: range.end,
            offset: self.scroll.offset(),
            row_h: m.row_h(),
            gap: self.geo.gap,
            focus: (!self.chips_focus && self.focus_visible).then(|| self.focus_index()),
            current: None,
            reduced,
        }
    }

    pub(super) fn show_grid(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let now = self.now;
        let skin = ui::skin();
        let m = &self.model;
        let mut t = m.window_start();
        while t < m.window_end() {
            let x = g.grid_x + m.fraction(t) * g.grid_w;
            glass_bench_ui::epg_time_tick(
                p,
                &skin,
                x,
                g.header_y,
                &crate::live::local_hm(t),
                x + 110.0 <= g.x + g.w,
            );
            t += tv_core::epg::STEP_SECS;
        }
        let on_name = self.name_focus || self.model.blocks(self.model.focus_row()).is_empty();
        let mut win = self.row_window(false);
        if !on_name {
            win.current = win.focus.take();
        }
        self.frame_rows = win.end - win.first;
        let area = g.area;
        let channel_area = Rect::new(g.x, area.y, g.ch_w, area.h);
        let cells = st.live_rows.grid_cells(p, channel_area, &self.model, &win);
        p.push_clip(skin.theme.ring_room(area));
        let focus_row = self.model.focus_row();
        let focus_time = self.model.focus_time();
        let focus_on = !self.chips_focus && self.focus_visible;
        for cell in &cells {
            let idx = cell.index;
            let Some(c) = self.model.channel(idx) else {
                continue;
            };
            self.hits.item(cell.rect, Some(area), idx + 1, 0);
            if let Some(tile) = cell.tile {
                lp::show_logo(st, p, tile, c);
            }
            let row_focus = idx == focus_row;
            for (bi, b) in self.model.blocks(idx).iter().enumerate() {
                let br = lp::block_rect(&self.model, &g, cell.rect.y, b);
                let focused =
                    row_focus && !self.name_focus && focus_time >= b.start && focus_time < b.end;
                let (title, time) = lp::block_text(c, b, self.guide_busy);
                let progress = match b.kind {
                    tv_core::epg::BlockKind::Event(i) => c.events[i].progress_at(now),
                    tv_core::epg::BlockKind::NoGuide => None,
                };
                glass_bench_ui::epg_block(
                    p,
                    &skin,
                    br,
                    &glass_bench_ui::EpgBlockSpec {
                        title: &title,
                        time: &time,
                        progress,
                        empty: b.kind == tv_core::epg::BlockKind::NoGuide,
                        focused,
                        focus: if focused && focus_on { 1.0 } else { 0.0 },
                        clip: area,
                    },
                );
                self.hits.item(br, Some(area), idx + 1, bi + 1);
            }
        }
        p.pop_clip();
        let rows_bottom = self
            .metrics()
            .row_rect(area, self.model.count().saturating_sub(1), win.offset)
            .bottom();
        if let Some(f) = self.model.now_fraction() {
            let x = g.grid_x + f * g.grid_w;
            glass_bench_ui::epg_now_line(
                p,
                x,
                g.header_y,
                rows_bottom.min(area.bottom()),
                crate::theme::Hue::LiveNow.color(),
            );
        }
        if let Some(d) = g.detail {
            let channel = self.model.focused_channel();
            let event = self.model.focused_event();
            st.live_cards.detail(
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

    pub(super) fn show_panel(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let w = (g.w * 0.6).clamp(420.0, 900.0).min(g.w);
        let r = Rect::new(g.x + (g.w - w) * 0.5, g.area.y + 20.0, w, 360.0);
        self.draw_panel(st, p, r, 1.0);
    }

    pub(super) fn draw_panel(&mut self, st: &mut Stage, p: &mut Painter, r: Rect, k: f32) {
        let Some(panel) = self.panel.clone() else {
            return;
        };
        let Some(c) = self.model.channel(panel.row) else {
            return;
        };
        let Some(e) = c.events.get(panel.event) else {
            return;
        };
        let scaled = |r: Rect| Rect::new(r.x * k, r.y * k, r.w * k, r.h * k);
        self.hits.item(scaled(r), None, 0, 99);
        let info = self
            .prog_info
            .as_ref()
            .filter(|(k, _)| *k == (panel.row, panel.event))
            .map(|(_, i)| i);
        let out = st.live_cards.panel(
            p,
            &crate::live_cards::PanelSpec {
                rect: r,
                channel: c,
                event: e,
                info,
                focus_visible: self.focus_visible,
                reduced: false,
            },
        );
        if let (Some(pr), Some(url)) = (out.poster, info.and_then(|i| i.poster_url.clone())) {
            let src = crate::images::ImageSource::Url(url);
            st.tex.want(src.clone(), crate::textures::POSTER_SIZE);
            ui::look().fill(
                p,
                pr,
                10.0,
                glass_bench_ui::Tone::Paper,
                ui::skin().txt(0.08).a,
            );
            if let Some(ready) = st.tex.get(&src, crate::textures::POSTER_SIZE) {
                glass_bench_ui::cover_image(
                    p,
                    glass_bench_ui::CoverLayer {
                        tex: ready.tex,
                        size: ready.size,
                        fade: ready.fade,
                    },
                    pr,
                    10.0,
                    (0.5, 0.5),
                    crate::theme::Hue::Image.color(),
                    1.0,
                );
            }
        }
        self.hits.item(scaled(out.play), None, 0, 98);
    }

    pub(super) fn draw_channel_list(&mut self, st: &mut Stage, p: &mut Painter) {
        let area = self.geo.area;
        let win = self.row_window(false);
        self.frame_rows = win.end - win.first;
        let rows = st
            .live_rows
            .list_rows(p, area, &self.model, self.now, self.guide_busy, &win);
        for row in &rows {
            self.hits.item(row.rect, Some(area), row.index + 1, 0);
            if let (Some(tile), Some(c)) = (row.tile, self.model.channel(row.index)) {
                lp::show_logo(st, p, tile, c);
            }
        }
    }

    pub(super) fn show_programmes(&mut self, st: &mut Stage, p: &mut Painter) {
        let g = self.geo;
        let events = self.programme_events();
        let mut win = self.row_window(false);
        win.focus = (self.focus_visible && !self.chips_focus).then_some(self.prog_sel);
        self.frame_rows = win.end - win.first;
        let area = g.area;
        let rows = st
            .live_rows
            .programme_rows(p, area, &events, self.now, &win);
        for row in &rows {
            self.hits.item(row.rect, Some(area), row.index + 1, 0);
        }
        if events.is_empty() {
            let (title, hint) = self.empty_text.clone();
            let (title, hint) = if title.is_empty() {
                (
                    "No guide data for this channel".to_string(),
                    "Refresh the guide to read it from the air".to_string(),
                )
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
        let style = TextStyle::new(64.0, 800, ui::ink()).width(300.0).lines(1);
        let w = st.r.measure_text(&self.entry, &style).width + 80.0;
        let r = Rect::new(g.x + g.w * 0.5 - w * 0.5, g.area.y + 30.0, w, 110.0);
        ui::look().fill(p, r, 40.0, glass_bench_ui::Tone::Paper, 0.96);
        glass_bench_ui::colored_text(
            p,
            (r.x + 40.0, r.y + 14.0),
            &self.entry,
            glass_bench_ui::ColoredText {
                width: Some(300.0),
                lines: 1,
                ..glass_bench_ui::ColoredText::new(64.0, 800, ui::ink())
            },
        );
    }

    pub fn focused_rect(&self) -> Option<Rect> {
        let (r, c) = self.grid_cell();
        self.hits.rect_of(r, c)
    }

    pub(super) fn focus_cell(&mut self, row: usize, col: usize) -> bool {
        self.read_focus = self.phone.is_some() && (row, col) == (0, super::phone::READ_SLOT);
        if self.read_focus {
            return true;
        }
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
        self.name_focus = col == 0 && self.on_grid();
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
