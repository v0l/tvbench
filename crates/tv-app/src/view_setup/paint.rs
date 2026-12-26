use super::*;
use crate::theme::Hue;

impl SetupView {
    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.geo = Geo::new(&lay);
        ui::backdrop(
            p,
            lay.full,
            Hue::WashGreen,
            &[
                ui::Glow {
                    rect: Rect::new(-200.0, 200.0, 1500.0, 1100.0),
                    hue: Hue::GlowGreen,
                },
                ui::Glow {
                    rect: Rect::new(lay.w - 820.0, -300.0, 1200.0, 900.0),
                    hue: Hue::GlowBlueSoft,
                },
            ],
        );
        if matches!(self.setup.screen, Screen::Sources)
            && let Some(ed) = self.setup.editor()
        {
            self.source_ui.paint(ed, st, p, env);
            if self.source_ui.phone_screen().is_none() {
                self.header(p, &lay);
            }
            return;
        }
        self.header(p, &lay);
        let copy = describe(&self.setup);
        self.hits.begin();
        let e = self.appear.value();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 36.0);
        if self.setup.keyboard().is_some() {
            self.draw_text_step(st, p, &copy, reduced);
        } else {
            self.show_page(st, p, &copy, reduced);
        }
        p.pop_transform();
        p.pop_alpha();
    }

    pub(super) fn header(&mut self, p: &mut Painter, lay: &Layout) {
        let current = step_of(&self.setup.screen);
        let finished = self.setup.finished;
        let (done, now) = if finished {
            (3, None)
        } else {
            (current, Some(current))
        };
        self.head.steps(
            p,
            Rect::new(96.0, 44.0, lay.right() - 96.0, 88.0),
            "tvbench",
            "Network\nSources\nDone",
            done,
            now,
        );
    }

    pub(super) fn title_block(
        &self,
        st: &mut Stage,
        p: &mut Painter,
        copy: &Copy,
        y: f32,
        width: f32,
    ) -> f32 {
        st.setup_cards.title(
            p,
            (self.geo.x, y),
            &crate::setup_cards::TitleSpec {
                title: &copy.title,
                sub: &copy.sub,
                width,
                sub_width: width.min(780.0),
            },
            400.0,
        )
    }

    pub(super) fn show_page(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        copy: &Copy,
        reduced: bool,
    ) {
        let g = self.geo;
        let title_w = if g.stacked { g.col_w } else { 820.0 };
        let end = self.title_block(st, p, copy, 200.0 + g.dy, title_w);
        let mut flow = end + 56.0;
        if copy.waiting {
            self.busy
                .bar(p, Rect::new(self.geo.x, flow, 560.0, 10.0), reduced);
            flow += 70.0;
        }
        let menu_top = if g.stacked { flow } else { 190.0 + g.dy };
        if matches!(self.setup.screen, Screen::Done { .. }) {
            let top = if g.stacked { flow } else { 330.0 + g.dy };
            self.show_done(st, p, top);
        }
        if !copy.rows.is_empty() {
            let rows = &copy.rows;
            let shown = rows.len().min(VISIBLE_ROWS);
            let panel = Rect::new(
                g.panel_x(g.x),
                menu_top,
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
                    selectable: true,
                })
                .collect();
            self.flow
                .show_following(p, &mut self.hits, panel, &flow, self.sel.target, reduced);
        }
    }

    pub(super) fn show_done(&self, st: &mut Stage, p: &mut Painter, top: f32) {
        let g = self.geo;
        let cx = g.panel_x(g.x) + g.panel_w() * 0.5;
        let ring = Rect::new(if g.stacked { g.x } else { cx - 110.0 }, top, 220.0, 220.0);
        st.setup_cards.done(p, ring);
    }

    pub(super) fn draw_text_step(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        copy: &Copy,
        reduced: bool,
    ) {
        let Some(kb) = self.setup.keyboard() else {
            return;
        };
        let g = self.geo;
        ui::text_at(
            p,
            (g.x, 160.0 + g.dy),
            &copy.title,
            (52.0, 700, 1.0),
            Some(g.col_w.min(1080.0)),
            1,
        );
        let lift = if g.stacked { 60.0 } else { 0.0 };
        if g.stacked {
            glass_bench_ui::colored_text(
                p,
                (g.x, 222.0 + g.dy),
                &copy.sub,
                glass_bench_ui::ColoredText {
                    width: Some(g.col_w),
                    lines: 2,
                    leading: Some(1.3),
                    ..glass_bench_ui::ColoredText::new(28.0, 400, txt(0.72))
                },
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

        osk::show_keys(p, &mut st.r, &mut self.hits, kb, &self.keys, keys_x, keys_y);

        if g.stacked {
            return;
        }
        let side = Rect::new(g.x + 1164.0, 262.0 + g.dy, 564.0, 440.0);
        ui::glass(p, side, 40.0, 0.2);
        glass_bench_ui::colored_text(
            p,
            (side.x + 40.0, side.y + 40.0),
            &copy.sub,
            glass_bench_ui::ColoredText {
                width: Some(side.w - 80.0),
                lines: 8,
                leading: Some(1.45),
                ..glass_bench_ui::ColoredText::new(30.0, 400, txt(0.78))
            },
        );
        let hint = "Arrows move, select types a key. A keyboard plugged into the box works too.";
        glass_bench_ui::colored_text(
            p,
            (side.x + 40.0, side.bottom() - 150.0),
            hint,
            glass_bench_ui::ColoredText {
                width: Some(side.w - 80.0),
                lines: 4,
                leading: Some(1.4),
                ..glass_bench_ui::ColoredText::new(26.0, 400, txt(0.55))
            },
        );
    }
}
