use super::*;

impl SetupView {
    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.geo = Geo::new(&lay);
        p.gradient(lay.full, 0.0, INK, Color::hex(0x12261f), 160.0);
        p.radial(
            Rect::new(-200.0, 200.0, 1500.0, 1100.0),
            0.0,
            Color::hex(0x2f7a5f).alpha(0.26),
            Color::hex(0x2f7a5f).alpha(0.0),
        );
        p.radial(
            Rect::new(lay.w - 820.0, -300.0, 1200.0, 900.0),
            0.0,
            Color::hex(0x3b4f8a).alpha(0.2),
            Color::hex(0x3b4f8a).alpha(0.0),
        );
        p.snapshot_backdrop();
        if matches!(self.setup.screen, Screen::Sources)
            && let Some(ed) = self.setup.editor()
        {
            self.source_ui.paint(ed, st, p, env);
            self.paint_header(st, p, &lay);
            return;
        }
        self.paint_header(st, p, &lay);
        let copy = describe(&self.setup);
        self.hits.begin();
        let e = self.appear.value();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 36.0);
        if self.setup.keyboard().is_some() {
            self.paint_entry(st, p, &copy, reduced);
        } else {
            self.paint_page(st, p, &copy, reduced);
        }
        p.pop_transform();
        p.pop_alpha();
    }

    pub(super) fn paint_header(&self, st: &mut Stage, p: &mut Painter, lay: &Layout) {
        p.text(96.0, 58.0, "tvbench", TextStyle::new(38.0, 700, txt(1.0)));
        let labels = ["Network", "Sources", "Done"];
        let current = step_of(&self.setup.screen);
        let style = |c: Color, w: u16| TextStyle::new(28.0, w, c);
        let mut widths = Vec::new();
        for l in labels {
            widths.push(
                st.r.measure_text(&format!("{l} done"), &style(INK, 700))
                    .width
                    + 56.0,
            );
        }
        let total: f32 = widths.iter().sum::<f32>() + 12.0 * 2.0;
        let bar = Rect::new(lay.right() - total - 16.0, 44.0, total + 16.0, 88.0);
        ui::glass(p, bar, 44.0, 0.15);
        let mut x = bar.x + 8.0;
        for (i, l) in labels.iter().enumerate() {
            let pill = Rect::new(x, bar.y + 8.0, widths[i], 72.0);
            let active = i == current;
            let done = i < current || self.setup.finished;
            if active && !self.setup.finished {
                p.fill(pill, 36.0, paper(0.96));
            }
            let color = if active && !self.setup.finished {
                INK
            } else if done {
                paper(0.9)
            } else {
                txt(0.5)
            };
            let label = if done && !(active && !self.setup.finished) {
                format!("{l} done")
            } else {
                l.to_string()
            };
            let lw = st.r.measure_text(&label, &style(color, 700)).width;
            let scale = if lw + 40.0 > widths[i] {
                widths[i] / (lw + 40.0)
            } else {
                1.0
            };
            p.push_scale_about(pill.x + pill.w * 0.5, pill.y + 36.0, scale);
            p.text(
                pill.x,
                pill.y + (72.0 - 28.0 * 1.25) * 0.5,
                &label,
                style(color, if active { 700 } else { 500 })
                    .width(pill.w)
                    .align(TextAlign::Center),
            );
            p.pop_transform();
            x += widths[i] + 12.0;
        }
    }

    pub(super) fn title_block(&self, st: &mut Stage, p: &mut Painter, copy: &Copy, y: f32, width: f32) -> f32 {
        let title = TextStyle::new(60.0, 700, txt(1.0))
            .width(width)
            .lines(3)
            .leading(1.08);
        let m = st.r.measure_text(&copy.title, &title);
        p.text(self.geo.x, y, &copy.title, title);
        let sub = TextStyle::new(30.0, 400, txt(0.72))
            .width(width.min(780.0))
            .lines(5)
            .leading(1.4);
        let sy = y + m.height + 28.0;
        let sm = st.r.measure_text(&copy.sub, &sub);
        p.text(self.geo.x, sy, &copy.sub, sub);
        sy + sm.height
    }

    pub(super) fn paint_page(&mut self, st: &mut Stage, p: &mut Painter, copy: &Copy, reduced: bool) {
        let g = self.geo;
        let title_w = if g.stacked { g.col_w } else { 820.0 };
        let end = self.title_block(st, p, copy, 200.0 + g.dy, title_w);
        let mut flow = end + 56.0;
        if copy.waiting {
            self.paint_waiting(p, flow, reduced);
            flow += 70.0;
        }
        let menu_top = if g.stacked { flow } else { 190.0 + g.dy };
        if matches!(self.setup.screen, Screen::Done { .. }) {
            let top = if g.stacked { flow } else { 330.0 + g.dy };
            self.paint_done(p, top);
        }
        if !copy.rows.is_empty() {
            self.paint_menu(p, &copy.rows, menu_top, reduced);
        }
    }

    pub(super) fn paint_waiting(&self, p: &mut Painter, y: f32, reduced: bool) {
        let track = Rect::new(self.geo.x, y, 560.0, 10.0);
        p.fill(track, 5.0, paper(0.12));
        p.push_clip(track);
        if reduced {
            p.fill(
                Rect::new(track.x, track.y, track.w * 0.4, track.h),
                5.0,
                paper(0.8),
            );
        } else {
            let sweep = (self.t * 0.7).rem_euclid(1.6) / 1.6;
            let w = 180.0;
            let x = track.x - w + (track.w + w) * sweep;
            p.fill(Rect::new(x, track.y, w, track.h), 5.0, paper(0.85));
        }
        p.pop_clip();
    }

    pub(super) fn paint_done(&self, p: &mut Painter, top: f32) {
        let g = self.geo;
        let cx = g.panel_x(g.x) + g.panel_w() * 0.5;
        let ring = Rect::new(if g.stacked { g.x } else { cx - 110.0 }, top, 220.0, 220.0);
        p.glow(ring, 110.0, 60.0, Color::hex(0x6fd3a5).alpha(0.35));
        p.fill(ring, 110.0, Color::hex(0x6fd3a5));
        let corner = (ring.x + 92.0, ring.y + 148.0);
        let dots = |p: &mut Painter, from: (f32, f32), to: (f32, f32), n: usize| {
            for i in 0..=n {
                let k = i as f32 / n as f32;
                let x = from.0 + (to.0 - from.0) * k;
                let y = from.1 + (to.1 - from.1) * k;
                p.fill(Rect::new(x - 8.0, y - 8.0, 16.0, 16.0), 8.0, INK);
            }
        };
        dots(p, (ring.x + 58.0, ring.y + 112.0), corner, 8);
        dots(p, corner, (ring.x + 166.0, ring.y + 70.0), 14);
    }

    pub(super) fn paint_menu(&mut self, p: &mut Painter, rows: &[Row], top: f32, reduced: bool) {
        let shown = rows.len().min(VISIBLE_ROWS);
        let g = self.geo;
        let panel = Rect::new(
            g.panel_x(g.x),
            top,
            g.panel_w(),
            shown as f32 * ROW_PITCH + 12.0,
        );
        let flow: Vec<FlowRow> = rows
            .iter()
            .map(|r| FlowRow {
                title: &r.title,
                detail: r.detail.as_deref().unwrap_or(""),
                value: "",
                error: false,
                icon: None,
                signal: r.signal,
            })
            .collect();
        let offset = self.hits.row_offset();
        paint_flow_rows(p, &mut self.hits, panel, &flow, offset, self.sel.value, reduced);
    }

    pub(super) fn paint_entry(&mut self, st: &mut Stage, p: &mut Painter, copy: &Copy, reduced: bool) {
        let Some(kb) = self.setup.keyboard() else {
            return;
        };
        let g = self.geo;
        let title = TextStyle::new(52.0, 700, txt(1.0))
            .width(g.col_w.min(1080.0))
            .lines(1);
        p.text(g.x, 160.0 + g.dy, &copy.title, title);
        let lift = if g.stacked { 60.0 } else { 0.0 };
        if g.stacked {
            p.text(
                g.x,
                222.0 + g.dy,
                &copy.sub,
                TextStyle::new(28.0, 400, txt(0.72))
                    .width(g.col_w)
                    .lines(2)
                    .leading(1.3),
            );
        }
        let keys_x = g.x;
        let keys_y = g.keys_y() + lift;
        let field = Rect::new(g.x, 262.0 + g.dy + lift, 1068.0, 104.0);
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
                reduced,
                placeholder: "Start typing",
            },
        );
        self.hits.begin();
        self.hits.set_field(geom);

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
                    keys_x + c as f32 * (KEY_W + KEY_GAP),
                    keys_y + r as f32 * (KEY_H + KEY_GAP),
                    KEY_W,
                    KEY_H,
                );
                let f = self.keys.amt(r, c);
                self.hits.item(rect, None, r, c);
                osk::paint_key(p, rect, &kb.label(cell), f, 36.0, false);
            }
        }
        let ar = tv_core::setup::keyboard::ACTION_ROW;
        let mut x = keys_x;
        let y = keys_y + ar as f32 * (KEY_H + KEY_GAP) + 8.0;
        for (c, w) in ACTION_W.iter().enumerate() {
            let Some(cell) = kb.cell(ar, c) else { continue };
            let rect = Rect::new(x, y, *w, KEY_H);
            let f = self.keys.amt(ar, c);
            self.hits.item(rect, None, ar, c);
            let primary = matches!(cell, tv_core::setup::Cell::Done);
            let lit = matches!(cell, tv_core::setup::Cell::Shift) && kb.shift;
            osk::paint_key(
                p,
                rect,
                &kb.label(cell),
                f.max(if lit { 0.5 } else { 0.0 }),
                30.0,
                primary,
            );
            x += w + KEY_GAP;
        }

        if g.stacked {
            return;
        }
        let side = Rect::new(g.x + 1164.0, 262.0 + g.dy, 564.0, 440.0);
        ui::glass(p, side, 40.0, 0.2);
        let sub = TextStyle::new(30.0, 400, txt(0.78))
            .width(side.w - 80.0)
            .lines(8)
            .leading(1.45);
        p.text(side.x + 40.0, side.y + 40.0, &copy.sub, sub);
        let hint = "Arrows move, select types a key. A keyboard plugged into the box works too.";
        p.text(
            side.x + 40.0,
            side.bottom() - 150.0,
            hint,
            TextStyle::new(26.0, 400, txt(0.55))
                .width(side.w - 80.0)
                .lines(4)
                .leading(1.4),
        );
    }
}
