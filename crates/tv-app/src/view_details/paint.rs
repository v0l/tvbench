use super::*;

impl DetailsView {
    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.fit(&lay);
        self.sync_phone(env);
        if self.phone.is_some() {
            return self.paint_phone(st, p, env);
        }
        let (dx, dy) = (self.dx, self.dy);
        let e = self.enter.value();
        let (accent, drift) = self.paint_backdrop(st, p, env);

        let pr = self.poster_rect();
        let mut look = ui::card_look(0.0);
        look.title_below = false;
        look.dim = 0.0;
        look.badges = false;
        look.radius = 20.0 + 8.0 * e;
        ui::card(st, p, &self.item, pr, look);

        let tx = 520.0 + dx;
        let tw = self.text_w;
        let slide = (1.0 - e) * 60.0;
        let text_a = ((e - 0.35) / 0.65).clamp(0.0, 1.0);
        p.push_alpha(text_a);
        p.push_translate(slide, 0.0);
        let kind = match &self.item.metadata_from {
            Some(s) => format!("{}   from {}", self.item.kind.label(), s),
            None => self.item.kind.label().to_string(),
        };
        ui::text_at(p, (tx, 220.0 + dy), &kind, (28.0, 500, 0.7), Some(600.0), 0);
        let end = ui::hero_text(
            st,
            p,
            &self.item,
            tx,
            262.0 + dy,
            tw,
            1.0,
            76.0,
            4,
            f32::MAX,
            self.audio_note.text(&env.audio, &self.item.media),
        );
        let mut by = end + 34.0;
        if let Some(err) = &self.error {
            ui::message(p, tx, by, "Details could not load.", err);
            by += 130.0;
        }
        if self.loading {
            let look = ui::look();
            look.fill(
                p,
                Rect::new(tx, by, 760.0, 30.0),
                10.0,
                glass_bench_ui::Tone::Paper,
                0.09,
            );
            look.fill(
                p,
                Rect::new(tx, by + 46.0, 520.0, 30.0),
                10.0,
                glass_bench_ui::Tone::Paper,
                0.06,
            );
            by += 100.0;
        }
        self.hits.begin();
        let labels: Vec<&str> = self.buttons.iter().map(|(l, _)| l.as_str()).collect();
        let slots = glass_bench_widgets::layout::wrap_buttons(
            &ui::skin().theme,
            &labels,
            lay.right() - tx,
            &mut st.r,
        );
        for (i, (label, _)) in self.buttons.iter().enumerate() {
            let primary = i == 0;
            let slot = slots[i];
            let w = ui::button(
                st,
                p,
                label,
                tx + slot.x,
                by + slot.y,
                self.anim.amt(0, i),
                self.anim.shine_at(0, i, reduced),
                primary,
                accent,
            );
            self.hits
                .item(Rect::new(tx + slot.x, by + slot.y, w, slot.h), None, 0, i);
        }
        let by = by + slots.last().map_or(0.0, |s| s.y);
        let mut warn_h = 0.0;
        if let Some(w) = self.warn.clone() {
            warn_h = self.warning_block(st, p, &w, tx, by + 108.0, tw, accent);
        }
        if !self.item.cast.is_empty() {
            let line = format!("Cast   {}", self.item.cast.join(", "));
            ui::text_at(
                p,
                (tx, by + 118.0 + warn_h),
                &line,
                (26.0, 400, 0.62),
                Some((tw - 80.0).min(1100.0)),
                1,
            );
        }
        if self.item.kind == MediaKind::Channel
            && let Some((now, next)) = ui::now_line(&self.guide, now_secs())
        {
            ui::text_at(
                p,
                (tx, by + 118.0),
                &now,
                (28.0, 700, 0.9),
                Some((tw - 80.0).min(1100.0)),
                1,
            );
            if let Some(next) = next {
                ui::text_at(
                    p,
                    (tx, by + 162.0),
                    &next,
                    (26.0, 400, 0.62),
                    Some((tw - 80.0).min(1100.0)),
                    1,
                );
            }
        }
        p.pop_transform();
        p.pop_alpha();

        let kids = self.children().to_vec();
        let kr = self.kids_row();
        if !kids.is_empty() {
            p.push_alpha(text_a);
            ui::text_at(
                p,
                (96.0 + dx, 790.0 + dy),
                self.children_title(),
                (34.0, 700, 0.9),
                None,
                0,
            );
            p.push_clip(Rect::new(0.0, 820.0 + dy, lay.w, 260.0));
            let sx = self.xscroll.offset();
            for (i, c) in kids.iter().enumerate() {
                let x = 96.0 + dx + i as f32 * 340.0 - sx;
                if x > lay.w || x < -340.0 {
                    continue;
                }
                let rect = Rect::new(x, 850.0 + dy, 312.0, 175.0);
                let look = self.anim.look(kr, i, reduced, drift);
                ui::card(st, p, c, rect, look);
                self.hits.item(
                    Rect::new(rect.x, rect.y, rect.w, rect.h + 40.0),
                    Some(Rect::new(0.0, 820.0 + dy, lay.w, 260.0)),
                    kr,
                    i,
                );
            }
            p.pop_clip();
            p.pop_alpha();
        }
        let _: Option<MediaId> = None;
    }

    pub(super) fn paint_backdrop(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        env: &Env,
    ) -> (Color, (f32, f32)) {
        let reduced = env.settings.reduced;
        let full = env.layout.full;
        self.backdrop.show(st, &self.item, reduced);
        let drift = ui::ambient_drift(st, self.t, reduced);
        let accent = self.backdrop.paint(st, p, full, drift);
        p.snapshot_backdrop();
        p.push_alpha(self.enter.value());
        p.blurred_backdrop(full, 0.0, 0.85);
        ui::look().wash(p, full, 0.5);
        p.gradient(
            Rect::new(full.x, full.y, full.w, 300.0),
            0.0,
            ink().alpha(0.6),
            ink().alpha(0.0),
            180.0,
        );
        p.gradient(
            Rect::new(full.x, full.bottom() - 480.0, full.w, 480.0),
            0.0,
            ink().alpha(0.0),
            ink().alpha(0.85),
            180.0,
        );
        p.pop_alpha();
        (accent, drift)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn warning_block(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        w: &Warn,
        x: f32,
        y: f32,
        max_w: f32,
        accent: Color,
    ) -> f32 {
        let mut text = w.sentence.clone();
        if let Some(n) = &w.note {
            text.push(' ');
            text.push_str(n);
        }
        let focused = self.grid.focus().row == 1;
        let rect = self.notice.paint(p, (x, y), max_w, &text, focused);
        self.hits.item(rect, None, 1, 0);
        let mut total = rect.h + 12.0;
        if let Some(label) = w.target_label() {
            let by = y + total;
            let bw = ui::button(
                st,
                p,
                &format!("Play transcoded: {label}"),
                x,
                by,
                self.anim.amt(2, 0),
                self.anim.shine_at(2, 0, false),
                false,
                accent,
            );
            self.hits.item(Rect::new(x, by, bw, 88.0), None, 2, 0);
            total += 88.0 + 12.0;
        }
        total
    }
}
