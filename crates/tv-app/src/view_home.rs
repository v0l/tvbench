use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::Rect;
use tv_core::media::{MediaId, MediaItem};
use tv_core::motion::{Tween, curve, time};
use tv_core::provider::RowRole;
use tv_render::{Painter, TextAlign, TextStyle};

use crate::app::Env;
use crate::data::{HomeRow, RowState};
use crate::stage::Stage;
use crate::ui::{self, Backdrop, FocusAnim, H, INK, TABS, W, paper};

pub const ROW_PITCH: f32 = 420.0;
const NAV_BOTTOM: f32 = 140.0;

pub enum Outcome {
    None,
    OpenDetails {
        item: Box<MediaItem>,
        from: Rect,
        slot: (usize, usize),
    },
    SwitchTab(usize),
    Back,
    Toast(String),
    Play(MediaId),
    ProvidersChanged,
}

pub struct HomeView {
    pub rows: Vec<HomeRow>,
    pub grid: FocusGrid,
    pub anim: FocusAnim,
    xscroll: Vec<Tween>,
    yscroll: Tween,
    pub backdrop: Backdrop,
    pub hero: MediaItem,
    pub t: f32,
    pub hide: Option<(usize, usize)>,
    first_row: usize,
    pub empty: bool,
    pub loading: bool,
    pub problems: Vec<String>,
}

fn wide_row(r: &HomeRow) -> bool {
    matches!(r.merged.role, RowRole::ContinueWatching | RowRole::NextUp)
}

impl HomeView {
    pub fn loading() -> HomeView {
        HomeView::build(Vec::new(), Vec::new(), true)
    }

    pub fn restore_focus(&mut self, f: tv_core::focus::Focus, hide: Option<(usize, usize)>) {
        if f.row < self.grid.row_count() && self.grid.rows()[f.row].len > 0 {
            self.grid.set_focus(f.row, f.col);
            self.anim.sync(&self.grid, true);
            if let Some(it) = self.item_at(f.row, f.col) {
                self.hero = it.clone();
            }
            self.retarget(true, false);
        }
        self.hide = hide;
    }

    pub fn build(rows: Vec<HomeRow>, problems: Vec<String>, loading: bool) -> HomeView {
        let hero = rows.iter().find_map(|r| match &r.state {
            RowState::Ready(v) => v.first().map(|b| b.item.clone()),
            _ => None,
        });
        let empty = hero.is_none();
        let hero = hero.unwrap_or_else(|| {
            MediaItem::new(
                MediaId::new("none", "empty"),
                tv_core::media::MediaKind::Collection,
                "Nothing to show yet",
            )
        });
        let mut specs = vec![RowSpec::bar(TABS.len()), RowSpec::strip(2)];
        for r in &rows {
            let len = match &r.state {
                RowState::Ready(v) => v.len(),
                _ => 0,
            };
            specs.push(RowSpec::strip(len));
        }
        let mut grid = FocusGrid::new(specs);
        grid.set_focus(1, 0);
        grid.set_focus(0, 1);
        grid.set_focus(1, 0);
        let n = grid.row_count();
        let mut v = HomeView {
            rows,
            grid,
            anim: FocusAnim::new(),
            xscroll: (0..n).map(|_| Tween::new(0.0)).collect(),
            yscroll: Tween::new(0.0),
            backdrop: Backdrop::default(),
            hero,
            t: 0.0,
            hide: None,
            first_row: 2,
            empty,
            loading,
            problems,
        };
        v.anim.sync(&v.grid, true);
        v.retarget(true, false);
        v
    }

    pub fn item_at(&self, grid_row: usize, col: usize) -> Option<&MediaItem> {
        let i = grid_row.checked_sub(self.first_row)?;
        match &self.rows.get(i)?.state {
            RowState::Ready(v) => v.get(col).map(|b| &b.item),
            _ => None,
        }
    }

    fn pitch(&self, grid_row: usize) -> (f32, f32, f32) {
        let wide = self
            .rows
            .get(grid_row - self.first_row)
            .map(wide_row)
            .unwrap_or(false);
        if wide {
            (368.0, 207.0, 392.0)
        } else {
            (208.0, 312.0, 232.0)
        }
    }

    fn x_target(&self, row: usize) -> f32 {
        if row < self.first_row {
            return 0.0;
        }
        let (_, _, pitch) = self.pitch(row);
        let len = self.grid.rows()[row].len as f32;
        let col = self.grid.remembered(row) as f32;
        let visible = W - 192.0;
        (col * pitch).min((len * pitch - 24.0 - visible).max(0.0))
    }

    fn y_target(&self) -> f32 {
        let r = self.grid.focus().row;
        if r >= 3 {
            (r - 2) as f32 * ROW_PITCH
        } else {
            0.0
        }
    }

    fn retarget(&mut self, snap: bool, reduced: bool) {
        let dur = if reduced { 0.0 } else { time::SCROLL };
        for r in 0..self.grid.row_count() {
            let target = self.x_target(r);
            if self.xscroll[r].target() != target {
                self.xscroll[r].retarget(target, dur, curve::SCROLL);
                if snap {
                    self.xscroll[r].snap(target);
                }
            }
        }
        let yt = self.y_target();
        if self.yscroll.target() != yt {
            self.yscroll.retarget(yt, dur, curve::SCROLL);
            if snap {
                self.yscroll.snap(yt);
            }
        }
    }

    pub fn card_rect(&self, row: usize, col: usize) -> Rect {
        let (cw, ch, pitch) = self.pitch(row);
        let ri = (row - self.first_row) as f32;
        let ry = 700.0 - self.yscroll.value() + ri * ROW_PITCH;
        let x = 96.0 + col as f32 * pitch - self.xscroll[row].value();
        let r = Rect::new(x, ry, cw, ch);
        r.scale_about_center(1.0 + 0.11 * self.anim.amt(row, col).clamp(0.0, 1.25))
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        let before = self.grid.focus();
        let a = self.grid.press(key);
        match a {
            Action::Moved => {
                let f = self.grid.focus();
                if f != before {
                    self.anim.moved_to(f);
                    self.anim.sync(&self.grid, false);
                }
                if let Some(it) = self.item_at(f.row, f.col) {
                    self.hero = it.clone();
                }
                self.retarget(false, env.settings.reduced);
                Outcome::None
            }
            Action::Select => self.select(env),
            Action::Back => Outcome::Back,
            Action::LongSelect | Action::Blocked(_) => Outcome::None,
        }
    }

    fn select(&mut self, env: &mut Env) -> Outcome {
        let f = self.grid.focus();
        if f.row == 0 {
            return Outcome::SwitchTab(f.col);
        }
        if f.row == 1 {
            return if f.col == 0 {
                Outcome::Play(self.hero.id.clone())
            } else {
                let from = Rect::new(96.0, 560.0, 300.0, 88.0);
                let _ = env;
                Outcome::OpenDetails {
                    item: Box::new(self.hero.clone()),
                    from,
                    slot: (1, 1),
                }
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
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        self.backdrop.show(st, &self.hero, reduced);
        let drift = ui::drift_for(self.t, reduced);
        let accent = self.backdrop.paint(st, p, Rect::new(0.0, 0.0, W, H), drift);
        p.snapshot_backdrop();
        let y = self.yscroll.value();
        let hero_a = (1.0 - y / ROW_PITCH).clamp(0.0, 1.0);
        ui::blur_ramp(p, Rect::new(0.0, 470.0, W, 300.0), 40);
        p.blurred_backdrop(Rect::new(0.0, 770.0, W, 310.0), 0.0, 1.0);
        let dim = 0.35 + 0.35 * (1.0 - hero_a);
        p.gradient(
            Rect::new(0.0, 0.0, 1180.0, H),
            0.0,
            INK.alpha(0.88),
            INK.alpha(0.0),
            90.0,
        );
        p.gradient(
            Rect::new(0.0, 420.0, W, 660.0),
            0.0,
            INK.alpha(0.0),
            INK.alpha(0.55 + dim * 0.4),
            180.0,
        );
        p.gradient(
            Rect::new(0.0, 0.0, W, 220.0),
            0.0,
            INK.alpha(0.55),
            INK.alpha(0.0),
            180.0,
        );

        ui::glass(p, Rect::new(96.0, 44.0, 1180.0, 88.0), 44.0, 0.15);
        ui::tab_bar(st, p, &self.anim, Some(0), 110.0, 48.0, 1);
        ui::clock(p, &st.wall, W - 96.0, 70.0);

        if self.empty && self.loading {
            p.fill(Rect::new(96.0, 250.0, 760.0, 70.0), 14.0, paper(0.10));
            p.fill(Rect::new(96.0, 350.0, 520.0, 28.0), 10.0, paper(0.07));
            ui::skeleton_row(p, 96.0, 700.0, 368.0, 207.0, 392.0, 4, self.t);
            return;
        }
        if self.empty {
            let (title, hint) = if self.problems.is_empty() {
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
            ui::message(p, 96.0, 300.0, &title, &hint);
            return;
        }
        let end = ui::hero_text(st, p, &self.hero, 96.0, 230.0, 1000.0, hero_a, 88.0, 3);
        let by = end.max(500.0) + 26.0;
        let by = by.min(560.0);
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
        ui::button(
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

        for ri in 0..self.rows.len() {
            let grid_row = ri + self.first_row;
            let ry = 700.0 - y + ri as f32 * ROW_PITCH;
            if ry > H + 40.0 || ry < -ROW_PITCH {
                continue;
            }
            let focused = self.grid.focus().row == grid_row;
            let title = self.rows[ri].merged.title.clone();
            let top = (ry - 70.0).max(NAV_BOTTOM);
            p.push_clip(Rect::new(
                0.0,
                top,
                W,
                (ry - 70.0 + ROW_PITCH + 60.0 - top).max(0.0),
            ));
            p.text(
                96.0,
                ry - 56.0,
                &title,
                TextStyle::new(34.0, 700, crate::ui::txt(if focused { 1.0 } else { 0.72 }))
                    .width(1200.0)
                    .lines(1),
            );
            let (cw, ch, pitch) = self.pitch(grid_row);
            let sx = self.xscroll[grid_row].value();
            match &self.rows[ri].state {
                RowState::Ready(items) => {
                    for (ci, b) in items.iter().enumerate() {
                        if self.hide == Some((grid_row, ci)) {
                            continue;
                        }
                        let x = 96.0 + ci as f32 * pitch - sx;
                        if x > W + 40.0 || x + cw < -40.0 {
                            continue;
                        }
                        let look = self.anim.look(grid_row, ci, reduced, drift);
                        ui::card(st, p, &b.item, Rect::new(x, ry, cw, ch), look);
                    }
                }
                RowState::Failed(e) => {
                    ui::message(
                        p,
                        96.0,
                        ry + 10.0,
                        &format!("This row could not load: {e}."),
                        "Check the source in Settings.",
                    );
                }
                RowState::Loading => {
                    ui::skeleton_row(p, 96.0, ry, cw, ch, pitch, 6, self.t);
                }
            }
            p.pop_clip();
        }
        let _ = TextAlign::Left;
    }
}
