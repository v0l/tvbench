use super::*;

impl DetailsView {
    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.fit(&lay);
        let (dx, dy) = (self.dx, self.dy);
        let full = lay.full;
        let e = self.enter.value();
        self.backdrop.show(st, &self.item, reduced);
        let drift = ui::ambient_drift(st, self.t, reduced);
        let accent = self.backdrop.paint(st, p, full, drift);
        p.snapshot_backdrop();
        p.push_alpha(e);
        p.blurred_backdrop(full, 0.0, 0.85);
        p.fill(full, 0.0, INK.alpha(0.5));
        p.gradient(
            Rect::new(full.x, full.y, full.w, 300.0),
            0.0,
            INK.alpha(0.6),
            INK.alpha(0.0),
            180.0,
        );
        p.gradient(
            Rect::new(full.x, full.bottom() - 480.0, full.w, 480.0),
            0.0,
            INK.alpha(0.0),
            INK.alpha(0.85),
            180.0,
        );
        p.pop_alpha();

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
        p.text(
            tx,
            220.0 + dy,
            &kind,
            TextStyle::new(28.0, 500, crate::ui::txt(0.7)).width(600.0),
        );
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
            true,
        );
        let mut by = end + 34.0;
        if let Some(err) = &self.error {
            ui::message(p, tx, by, "Details could not load.", err);
            by += 130.0;
        }
        if self.loading {
            p.fill(Rect::new(tx, by, 760.0, 30.0), 10.0, paper(0.09));
            p.fill(Rect::new(tx, by + 46.0, 520.0, 30.0), 10.0, paper(0.06));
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
            warn_h = self.paint_warning(st, p, &w, tx, by + 108.0, tw, accent);
        }
        if !self.item.cast.is_empty() {
            let line = format!("Cast   {}", self.item.cast.join(", "));
            p.text(
                tx,
                by + 118.0 + warn_h,
                &line,
                TextStyle::new(26.0, 400, crate::ui::txt(0.62))
                    .width((tw - 80.0).min(1100.0))
                    .lines(1),
            );
        }
        if self.item.kind == MediaKind::Channel
            && let Some((now, next)) = ui::now_line(&self.guide, now_secs())
        {
            p.text(
                tx,
                by + 118.0,
                &now,
                TextStyle::new(28.0, 700, crate::ui::txt(0.9))
                    .width((tw - 80.0).min(1100.0))
                    .lines(1),
            );
            if let Some(next) = next {
                p.text(
                    tx,
                    by + 162.0,
                    &next,
                    TextStyle::new(26.0, 400, crate::ui::txt(0.62))
                        .width((tw - 80.0).min(1100.0))
                        .lines(1),
                );
            }
        }
        p.pop_transform();
        p.pop_alpha();

        let kids = self.children().to_vec();
        let kr = self.kids_row();
        if !kids.is_empty() {
            let title = match self.item.kind {
                MediaKind::Anime => "Episodes",
                MediaKind::Show => "Seasons",
                MediaKind::Album => "Tracks",
                _ => "Contents",
            };
            p.push_alpha(text_a);
            p.text(
                96.0 + dx,
                790.0 + dy,
                title,
                TextStyle::new(34.0, 700, crate::ui::txt(0.9)),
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
        let _ = Color::WHITE;
        let _: Option<MediaId> = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_warning(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        w: &Warn,
        x: f32,
        y: f32,
        max_w: f32,
        accent: Color,
    ) -> f32 {
        let size = 26.0;
        let pad = 22.0;
        let icon = 34.0;
        let text_w = max_w.min(1100.0) - icon - pad * 3.0;
        let mut text = w.sentence.clone();
        if let Some(n) = &w.note {
            text.push(' ');
            text.push_str(n);
        }
        let style = TextStyle::new(size, 500, crate::ui::txt(0.92)).width(text_w);
        let lines = st.r.measure_text(&text, &style).lines.max(1) as f32;
        let h = (lines * size * 1.3 + 28.0).max(60.0);
        let rect = Rect::new(x, y, text_w + icon + pad * 3.0, h);
        let f = self.anim.amt(1, 0).clamp(0.0, 1.0);
        glass_bench_ui::pill_focus(p, &ui::skin(), rect, 18.0, f, 0.14, 24.0);
        p.ring(rect, 18.0, 2.0, Color::new(1.0, 0.74, 0.38, 0.55 + 0.4 * f));
        let ic = Rect::new(x + pad, y + (h - icon) * 0.5, icon, icon);
        p.ring(ic, icon * 0.5, 3.0, Color::new(1.0, 0.74, 0.38, 1.0));
        p.text(
            ic.x,
            ic.y + (icon - 24.0 * 1.25) * 0.5,
            "!",
            TextStyle::new(24.0, 800, Color::new(1.0, 0.74, 0.38, 1.0))
                .width(icon)
                .align(glass_bench_render::TextAlign::Center)
                .lines(1),
        );
        p.text(
            x + pad * 2.0 + icon,
            y + (h - lines * size * 1.3) * 0.5,
            &text,
            style,
        );
        self.hits.item(rect, None, 1, 0);
        let mut total = h + 12.0;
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
