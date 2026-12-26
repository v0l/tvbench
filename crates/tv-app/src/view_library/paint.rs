use super::*;

impl LibraryView {
    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        self.sync_phone(env);
        if self.phone.is_some() {
            return self.paint_phone(st, p, env);
        }
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.fit(&lay);
        let full = lay.full;
        let f = self.grid.focus();
        let focus_item = self
            .item_at(f.row, f.col)
            .or_else(|| {
                self.shown
                    .first()
                    .and_then(|i| self.all.get(*i).map(|(it, _)| it))
            })
            .cloned();
        if let Some(it) = &focus_item {
            self.backdrop.show(st, it, reduced);
        }
        let drift = ui::ambient_drift(st, self.t, reduced);
        self.backdrop.paint(st, p, full, drift);
        glass_bench_ui::dimmed_backdrop(p, &ui::skin(), full, 0.9, 0.62);

        self.hits.begin();
        ui::clock(p, &st.wall, &lay);
        let x0 = self.x0;

        ui::text_at(p, (x0, 160.0), self.lib.title(), (52.0, 700, 1.0), None, 0);
        let mut x = x0 + 324.0;
        let skin = ui::skin();
        for (i, (_, label)) in self.lib.filters().iter().enumerate() {
            let style = TextStyle::new(28.0, 700, ink());
            let tw = st.r.measure_text(label, &style).width;
            let rect = Rect::new(x, 168.0, tw + 56.0, 56.0);
            self.hits.item(rect, None, 0, i);
            let amount = self.anim.amt(0, i).clamp(0.0, 1.0);
            let (fa, _) = ui::hover_split(amount);
            let on = i == self.filter_index();
            p.push_scale_about(rect.x + rect.w * 0.5, rect.y + 28.0, 1.0 + 0.08 * fa);
            if fa > 0.02 {
                ui::look().glow(p, rect, 28.0, 30.0, glass_bench_ui::Tone::Paper, 0.3 * fa);
            }
            if on {
                let look = skin.theme.selected_look(0.20);
                glass_bench_ui::selected_fill(p, &skin, rect, 28.0, look, 1.0 - fa);
            }
            glass_bench_ui::pill_focus(p, &skin, rect, 28.0, amount, 0.08, 0.0);
            let c = paper(if on { 1.0 } else { 0.75 }).mix(ink(), fa);
            let label_style = glass_bench_ui::ColoredText {
                width: Some(tw + 4.0),
                ..glass_bench_ui::ColoredText::new(28.0, 700, c)
            };
            glass_bench_ui::colored_text(p, (rect.x + 28.0, rect.y + 12.0), label, label_style);
            p.pop_transform();
            x += rect.w + 14.0;
        }
        let count = tv_core::count::counted(self.shown.len(), "title");
        ui::right_text(
            p,
            (lay.col_right() - 300.0, 180.0),
            &count,
            (28.0, 500, 0.6),
            300.0,
        );

        if self.loading {
            glass_bench_ui::skeleton_row(
                p,
                &ui::skin(),
                x0,
                300.0,
                CARD.0,
                CARD.1,
                PITCH_X,
                self.cols,
                self.t,
            );
            return;
        }
        if self.shown.is_empty() {
            ui::message(
                p,
                x0,
                360.0,
                "Nothing here yet.",
                "Add a source in Settings or pick another filter.",
            );
            return;
        }
        let cols = self.cols;
        p.push_clip(Rect::new(0.0, 250.0, lay.w, lay.h - 250.0));
        for (i, idx) in self.shown.iter().enumerate() {
            let (r, c) = (i / cols, i % cols);
            let row = r + 1;
            let rect = Rect::new(
                x0 + c as f32 * PITCH_X,
                300.0 + r as f32 * PITCH_Y - self.yscroll.offset(),
                CARD.0,
                CARD.1,
            );
            if rect.bottom() + 100.0 < 250.0 || rect.y > lay.h + 20.0 || self.hide == Some(i) {
                continue;
            }
            let delay = motion_delay(r, c);
            let a = glass_bench_core::motion::curve::FADE_IN.at((self.appear - delay) / 0.3);
            let lift = (1.0 - a) * 36.0;
            p.push_alpha(a);
            p.push_translate(0.0, lift);
            let look = self.anim.look(row, c, reduced, drift);
            ui::card(st, p, &self.all[*idx].0, rect, look);
            self.hits.item(
                Rect::new(rect.x, rect.y, rect.w, rect.h + 40.0),
                Some(Rect::new(0.0, 250.0, lay.w, lay.h - 250.0)),
                row,
                c,
            );
            p.pop_transform();
            p.pop_alpha();
        }
        p.pop_clip();
    }
}
