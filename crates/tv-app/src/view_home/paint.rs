use super::*;

const HERO_FADE: f32 = 240.0;
const HINTS_BAND: f32 = 150.0;

fn rail_clip(lay: &Layout, ry: f32, top: f32) -> Rect {
    let limit = if lay.h > 1400.0 {
        lay.h
    } else {
        lay.h - HINTS_BAND
    };
    let bottom = (ry - RAIL_HEAD + ROW_PITCH + 70.0).min(limit);
    Rect::new(0.0, top, lay.w, (bottom - top).max(0.0))
}

struct Rail<'a> {
    title: &'a str,
    ry: f32,
    grid_row: usize,
    focused: bool,
    count: usize,
}

impl HomeView {
    fn rail(
        &mut self,
        p: &mut Painter,
        lay: &Layout,
        r: &Rail,
        card: &mut dyn FnMut(&mut Painter, usize, Rect, &Self),
    ) {
        let top = (r.ry - RAIL_HEAD).max(NAV_BOTTOM);
        p.push_clip(rail_clip(lay, r.ry, top));
        ui::text_at(
            p,
            (96.0, (r.ry - 66.0).max(NAV_BOTTOM)),
            r.title,
            (34.0, 700, if r.focused { 1.0 } else { 0.72 }),
            Some(1200.0),
            1,
        );
        let (cw, ch, pitch) = self.pitch(r.grid_row);
        let sx = self.xscroll[r.grid_row].offset();
        for ci in 0..r.count {
            if self.hide == Some((r.grid_row, ci)) {
                continue;
            }
            let x = 96.0 + ci as f32 * pitch - sx;
            if x > lay.w + 40.0 || x + cw < -40.0 {
                continue;
            }
            card(p, ci, Rect::new(x, r.ry, cw, ch), self);
            let clip = Rect::new(0.0, top, lay.w, ROW_PITCH);
            self.hits.item(
                Rect::new(x, r.ry, cw, ch + 40.0),
                Some(clip),
                r.grid_row,
                ci,
            );
        }
        p.pop_clip();
    }

    pub(super) fn select(&mut self, env: &mut Env) -> Outcome {
        let f = self.grid.focus();
        if f.row == 1 && self.empty {
            return Outcome::ProvidersChanged;
        }
        if f.row == 1 {
            return if f.col == 0 {
                Outcome::Play(self.hero.id.clone())
            } else {
                let from = Rect::new(96.0, 560.0 + self.hero_dy, 300.0, 88.0);
                let _ = env;
                Outcome::OpenDetails {
                    item: Box::new(self.hero.clone()),
                    from,
                    slot: (1, 1),
                }
            };
        }
        if self.apps_row() == Some(f.row) {
            return match self.apps.get(f.col) {
                Some(a) => Outcome::OpenApp(a.id.clone()),
                None => Outcome::None,
            };
        }
        match self.item_at(f.row, f.col) {
            Some(it) => Outcome::OpenDetails {
                item: Box::new(it.clone()),
                from: self.card_rect(f.row, f.col),
                slot: (f.row, f.col),
            },
            None => Outcome::None,
        }
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        self.t += dt;
        self.anim.step(dt, env.settings.reduced);
        for t in &mut self.xscroll {
            t.step(dt);
        }
        self.yscroll.step(dt);
        self.backdrop.step(dt);
        if let Some(p) = &mut self.phone {
            p.step(dt);
        }
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.fit(&lay);
        self.sync_phone(env);
        if self.phone.is_some() {
            self.paint_phone(st, p, env);
            return;
        }
        let full = lay.full;
        let base = self.base;
        self.backdrop.show(st, &self.hero, reduced);
        let drift = ui::ambient_drift(st, self.t, reduced);
        let accent = self.backdrop.paint(st, p, full, drift);
        p.snapshot_backdrop();
        let y = self.yscroll.offset();
        let hero_a = (1.0 - y / HERO_FADE).clamp(0.0, 1.0);
        ui::blur_ramp(p, Rect::new(full.x, base - 230.0, full.w, 300.0), 40);
        p.blurred_backdrop(
            Rect::new(full.x, base + 70.0, full.w, full.bottom() - base - 70.0),
            0.0,
            1.0,
        );
        let dim = 0.35 + 0.35 * (1.0 - hero_a);
        p.gradient(
            Rect::new(
                full.x,
                full.y,
                1180.0 + (lay.w - 1920.0).max(0.0) * 0.2,
                full.h,
            ),
            0.0,
            ink().alpha(0.88),
            ink().alpha(0.0),
            90.0,
        );
        p.gradient(
            Rect::new(full.x, base - 280.0, full.w, full.bottom() - base + 280.0),
            0.0,
            ink().alpha(0.0),
            ink().alpha(0.55 + dim * 0.4),
            180.0,
        );
        p.gradient(
            Rect::new(full.x, full.y, full.w, 220.0),
            0.0,
            ink().alpha(0.55),
            ink().alpha(0.0),
            180.0,
        );

        self.hits.begin();
        ui::clock(p, &st.wall, &lay);

        if self.empty && self.loading {
            let look = ui::look();
            look.fill(
                p,
                Rect::new(96.0, 250.0, 760.0, 70.0),
                14.0,
                glass_bench_ui::Tone::Paper,
                0.10,
            );
            look.fill(
                p,
                Rect::new(96.0, 350.0, 520.0, 28.0),
                10.0,
                glass_bench_ui::Tone::Paper,
                0.07,
            );
            glass_bench_ui::skeleton_row(
                p,
                &ui::skin(),
                96.0,
                base,
                368.0,
                207.0,
                392.0,
                skeleton_count(&lay),
                self.t,
            );
            return;
        }
        if self.empty {
            let (title, hint) = if let tv_core::network::NetworkStatus::Down(why) = env.network {
                (
                    "No network.".to_string(),
                    format!("{}. Waiting for it.", why.detail()),
                )
            } else if self.problems.is_empty() {
                (
                    "No sources yet.".to_string(),
                    "Open Settings to add a source such as a Jellyfin server or a folder."
                        .to_string(),
                )
            } else {
                (
                    "Sources could not be reached.".to_string(),
                    self.problems.join(". ") + ". Check the address in Settings.",
                )
            };
            ui::message(p, 96.0, 300.0 + self.hero_dy, &title, &hint);
            return;
        }
        let hy = self.hero_dy;
        let hero_w = 1000.0_f32.min(lay.w - 192.0);
        if hero_a > 0.0 {
            let end = ui::hero_text(
                st,
                p,
                &self.hero,
                96.0,
                230.0 + hy,
                hero_w,
                hero_a,
                88.0,
                3,
                510.0 + hy,
                None,
            );
            let by = end.max(500.0 + hy) + 26.0;
            let by = by.min(530.0 + hy);
            p.push_alpha(hero_a);
            let w1 = ui::button(
                st,
                p,
                "Play",
                96.0,
                by,
                self.anim.amt(1, 0),
                self.anim.shine_at(1, 0, reduced),
                true,
                accent,
            );
            let w2 = ui::button(
                st,
                p,
                "More info",
                96.0 + w1 + 20.0,
                by,
                self.anim.amt(1, 1),
                self.anim.shine_at(1, 1, reduced),
                false,
                accent,
            );
            p.pop_alpha();
            if hero_a > 0.3 {
                self.hits.item(Rect::new(96.0, by, w1, 88.0), None, 1, 0);
                self.hits
                    .item(Rect::new(96.0 + w1 + 20.0, by, w2, 88.0), None, 1, 1);
            }
        }

        for ri in 0..self.total_rows() {
            let grid_row = ri + self.first_row;
            let ry = base - y + ri as f32 * ROW_PITCH;
            let focused = self.grid.focus().row == grid_row;
            if ry > full.bottom() + 40.0 || ry < -ROW_PITCH || (ry < NAV_BOTTOM && !focused) {
                continue;
            }
            if ri >= self.rows.len() {
                let rail = Rail {
                    title: "Apps",
                    ry,
                    grid_row,
                    focused,
                    count: self.apps.len(),
                };
                self.rail(p, &lay, &rail, &mut |p, ci, rect, v| {
                    let look = v.anim.look(grid_row, ci, reduced, drift);
                    crate::app_tile::paint(st, p, &v.apps[ci], rect, look);
                });
                continue;
            }
            let title = self.rows[ri].merged.title.clone();
            let (cw, ch, pitch) = self.pitch(grid_row);
            match &self.rows[ri].state {
                RowState::Ready(items) => {
                    let items = items.clone();
                    let rail = Rail {
                        title: &title,
                        ry,
                        grid_row,
                        focused,
                        count: items.len(),
                    };
                    self.rail(p, &lay, &rail, &mut |p, ci, rect, v| {
                        let look = v.anim.look(grid_row, ci, reduced, drift);
                        ui::card(st, p, &items[ci].item, rect, look);
                    });
                }
                RowState::Failed(e) => {
                    let msg = format!("This row could not load: {e}.");
                    let rail = Rail {
                        title: &title,
                        ry,
                        grid_row,
                        focused,
                        count: 0,
                    };
                    self.rail(p, &lay, &rail, &mut |_, _, _, _| {});
                    let top = (ry - RAIL_HEAD).max(NAV_BOTTOM);
                    p.push_clip(rail_clip(&lay, ry, top));
                    ui::message(p, 96.0, ry + 10.0, &msg, "Check the source in Settings.");
                    p.pop_clip();
                }
                RowState::Loading => {
                    let rail = Rail {
                        title: &title,
                        ry,
                        grid_row,
                        focused,
                        count: 0,
                    };
                    self.rail(p, &lay, &rail, &mut |_, _, _, _| {});
                    let top = (ry - RAIL_HEAD).max(NAV_BOTTOM);
                    p.push_clip(rail_clip(&lay, ry, top));
                    glass_bench_ui::skeleton_row(
                        p,
                        &ui::skin(),
                        96.0,
                        ry,
                        cw,
                        ch,
                        pitch,
                        6,
                        self.t,
                    );
                    p.pop_clip();
                }
            }
        }
        let _ = TextAlign::Left;
    }
}
