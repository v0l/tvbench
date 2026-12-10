use glass_bench_render::{Painter, TextAlign, TextStyle};
use tv_core::apps::AppEntry;
use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::Rect;
use tv_core::media::{MediaId, MediaItem};
use tv_core::motion::{Tween, curve, time};
use tv_core::provider::RowRole;

use crate::app::Env;
use crate::data::{HomeRow, RowState};
use crate::layout::Layout;
use crate::pointer::{Hits, Indicator, Pointable};
use crate::stage::Stage;
use crate::ui::{self, Backdrop, FocusAnim, INK, paper};

pub const ROW_PITCH: f32 = 470.0;
const ROW_LABEL: f32 = 60.0;
const ROW_BOTTOM_PAD: f32 = 40.0;
pub const APP_W: f32 = 320.0;
pub const APP_H: f32 = 180.0;
const NAV_BOTTOM: f32 = 140.0;

fn skeleton_count(lay: &Layout) -> usize {
    ((lay.w - 96.0) / 392.0).ceil() as usize
}

pub enum Outcome {
    None,
    OpenDetails {
        item: Box<MediaItem>,
        from: Rect,
        slot: (usize, usize),
    },
    FocusMenu,
    OpenApp(String),
    Back,
    Toast(String),
    Play(MediaId),
    PlayWith {
        id: MediaId,
        option: Option<String>,
        choice: tv_core::outlook::Choice,
    },
    ProvidersChanged,
    Sources(SourceCmd),
    SubtitlesChanged,
    LiveChanged,
    DeinterlaceChanged,
    AudioChanged,
    OpenNetwork,
    OpenMetadata,
    OpenLogs,
    OpenFixMatch(Box<MediaItem>),
    OpenChannels,
    PlayLive(MediaId),
    OpenTuner,
    OpenScan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceCmd {
    Add,
    Edit { id: String, test: bool },
    Toggle(String),
    Up(String),
    Remove(String),
}

impl HomeView {
    pub fn refresh_items(&mut self, keys: &[String], fill: &dyn Fn(&mut MediaItem) -> bool) -> usize {
        let mut n = 0;
        for row in &mut self.rows {
            if let crate::data::RowState::Ready(items) = &mut row.state {
                for b in items {
                    if keys.iter().any(|k| *k == b.item.id.to_string()) && fill(&mut b.item) {
                        n += 1;
                    }
                }
            }
        }
        n
    }

    pub fn visible_items(&self) -> Vec<MediaItem> {
        let mut out = Vec::new();
        for row in &self.rows {
            if let crate::data::RowState::Ready(items) = &row.state {
                out.extend(items.iter().take(8).map(|b| b.item.clone()));
            }
        }
        out
    }
}

pub struct HomeView {
    pub rows: Vec<HomeRow>,
    pub apps: Vec<AppEntry>,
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
    view_w: f32,
    view_h: f32,
    anchor: f32,
    base: f32,
    hero_dy: f32,
    fit_rows: usize,
    hits: Hits,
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
        HomeView::build_with_apps(rows, problems, loading, Vec::new())
    }

    pub fn build_with_apps(
        rows: Vec<HomeRow>,
        problems: Vec<String>,
        loading: bool,
        apps: Vec<AppEntry>,
    ) -> HomeView {
        let rows: Vec<HomeRow> = rows
            .into_iter()
            .filter(|r| !matches!(&r.state, RowState::Ready(v) if v.is_empty()))
            .collect();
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
        let mut specs = vec![RowSpec::strip(0), RowSpec::strip(2)];
        for r in &rows {
            let len = match &r.state {
                RowState::Ready(v) => v.len(),
                _ => 0,
            };
            specs.push(RowSpec::strip(len));
        }
        if !apps.is_empty() && !empty {
            specs.push(RowSpec::strip(apps.len()));
        }
        let apps = if empty { Vec::new() } else { apps };
        let mut grid = FocusGrid::new(specs);
        grid.set_focus(1, 0);
        let n = grid.row_count();
        let mut v = HomeView {
            rows,
            apps,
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
            view_w: 1920.0,
            view_h: 1080.0,
            anchor: tv_core::scroll::ANCHOR,
            base: 700.0,
            hero_dy: 0.0,
            fit_rows: 1,
            hits: Hits::default(),
        };
        v.anim.sync(&v.grid, true);
        v.retarget(true, false);
        v
    }

    pub fn apps_row(&self) -> Option<usize> {
        (!self.apps.is_empty()).then_some(self.first_row + self.rows.len())
    }

    fn total_rows(&self) -> usize {
        self.rows.len() + usize::from(!self.apps.is_empty())
    }

    pub fn item_at(&self, grid_row: usize, col: usize) -> Option<&MediaItem> {
        let i = grid_row.checked_sub(self.first_row)?;
        match &self.rows.get(i)?.state {
            RowState::Ready(v) => v.get(col).map(|b| &b.item),
            _ => None,
        }
    }

    fn pitch(&self, grid_row: usize) -> (f32, f32, f32) {
        if self.apps_row() == Some(grid_row) {
            return (APP_W, APP_H, APP_W + 24.0);
        }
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

    pub fn fit(&mut self, lay: &Layout) {
        let base = lay.rows_base();
        let changed = (lay.w - self.view_w).abs() > 0.5
            || (lay.h - self.view_h).abs() > 0.5
            || (base - self.base).abs() > 0.5
            || lay.rows_fit() != self.fit_rows;
        self.view_w = lay.w;
        self.view_h = lay.h;
        self.anchor = lay.anchor;
        self.base = base;
        self.fit_rows = lay.rows_fit();
        self.hero_dy = lay.hero_dy();
        if changed {
            let targets: Vec<f32> = (0..self.grid.row_count())
                .map(|r| self.x_target(r))
                .collect();
            for (t, v) in self.xscroll.iter_mut().zip(targets) {
                t.retarget(v, 0.0, curve::SCROLL);
                t.snap(v);
            }
            let yt = self.y_target();
            self.yscroll.retarget(yt, 0.0, curve::SCROLL);
            self.yscroll.snap(yt);
        }
    }

    fn x_target(&self, row: usize) -> f32 {
        if row < self.first_row {
            return 0.0;
        }
        let (_, _, pitch) = self.pitch(row);
        let len = self.grid.rows()[row].len as f32;
        let col = self.grid.remembered(row) as f32;
        let visible = self.view_w - 192.0;
        (col * pitch).min((len * pitch - 24.0 - visible).max(0.0))
    }

    fn row_box(&self, grid_row: usize) -> (f32, f32) {
        let (_, ch, _) = self.pitch(grid_row);
        let ri = grid_row.saturating_sub(self.first_row);
        (self.base + ri as f32 * ROW_PITCH, ch + ROW_LABEL)
    }

    fn content_h(&self) -> f32 {
        let total = self.total_rows();
        if total == 0 {
            return 0.0;
        }
        let (top, h) = self.row_box(self.first_row + total - 1);
        top + h + ROW_BOTTOM_PAD
    }

    fn y_target(&self) -> f32 {
        let r = self.grid.focus().row;
        if r <= self.first_row || self.total_rows() == 0 {
            return 0.0;
        }
        let (top, h) = self.row_box(r);
        let spec = tv_core::scroll::ScrollSpec::new(self.content_h(), self.view_h, self.anchor);
        tv_core::scroll::scroll_target(&spec, top, h)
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
        let ry = self.base - self.yscroll.value() + ri * ROW_PITCH;
        let x = 96.0 + col as f32 * pitch - self.xscroll[row].value();
        let r = Rect::new(x, ry, cw, ch);
        r.scale_about_center(1.0 + 0.11 * self.anim.amt(row, col).clamp(0.0, 1.25))
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.fit(&env.layout);
        let before = self.grid.focus();
        let a = self.grid.press(key);
        match a {
            Action::Moved => {
                self.after_move(before, env);
                Outcome::None
            }
            Action::Select => self.select(env),
            Action::Back => Outcome::Back,
            Action::Blocked(Key::Up) => Outcome::FocusMenu,
            Action::LongSelect | Action::Blocked(_) => Outcome::None,
        }
    }

    fn after_move(&mut self, before: tv_core::focus::Focus, env: &Env) {
        let f = self.grid.focus();
        if f != before {
            self.anim.moved_to(f);
            self.anim.sync(&self.grid, false);
        }
        if let Some(it) = self.item_at(f.row, f.col) {
            self.hero = it.clone();
        }
        self.retarget(false, env.settings.reduced);
    }

    fn row_max_x(&self, row: usize) -> f32 {
        let (_, _, pitch) = self.pitch(row);
        let len = self.grid.rows()[row].len as f32;
        (len * pitch - 24.0 - (self.view_w - 192.0)).max(0.0)
    }

    fn max_y(&self) -> f32 {
        (self.content_h() - self.view_h).max(0.0)
    }
}

impl crate::nav::Screen for HomeView {
    fn grid(&self) -> &FocusGrid {
        &self.grid
    }

    fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        HomeView::press(self, key, env)
    }

    fn show_focus(&mut self, on: bool) {
        if on {
            self.anim.sync(&self.grid, false);
        } else {
            self.anim.blur(&self.grid);
        }
    }
}

impl Pointable for HomeView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, _env: &mut Env) -> bool {
        let before = self.grid.focus();
        if !self.grid.focus_at(row, col) {
            return false;
        }
        self.anim.moved_to(self.grid.focus());
        self.anim.sync(&self.grid, false);
        let f = self.grid.focus();
        if f != before
            && let Some(it) = self.item_at(f.row, f.col)
        {
            self.hero = it.clone();
        }
        true
    }

    fn nav(&mut self, n: tv_core::focus::Nav, env: &mut Env) -> bool {
        let before = self.grid.focus();
        let moved = self.grid.navigate(n);
        if moved {
            self.after_move(before, env);
        }
        moved
    }

    fn key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press(key, env)
    }

    fn scroll(&mut self, at: (f32, f32), dx: f32, dy: f32, direct: bool, env: &mut Env) -> bool {
        let dur = if direct || env.settings.reduced {
            0.0
        } else {
            0.12
        };
        if dx.abs() > dy.abs() {
            let Some(row) = self.hits.row_at(at.1).filter(|r| *r >= self.first_row) else {
                return false;
            };
            let to = (self.xscroll[row].target() + dx).clamp(0.0, self.row_max_x(row));
            if to == self.xscroll[row].target() {
                return false;
            }
            self.xscroll[row].retarget(to, dur, curve::SCROLL);
            return true;
        }
        let to = (self.yscroll.target() + dy).clamp(0.0, self.max_y());
        if to == self.yscroll.target() {
            return false;
        }
        self.yscroll.retarget(to, dur, curve::SCROLL);
        true
    }

    fn type_ahead(&mut self, c: char, env: &mut Env) -> bool {
        let f = self.grid.focus();
        if f.row < self.first_row {
            return false;
        }
        let len = self.grid.rows()[f.row].len;
        let starts = |s: &MediaItem| s.title.to_lowercase().starts_with(c);
        let hit = (1..=len)
            .map(|d| (f.col + d) % len)
            .find(|col| self.item_at(f.row, *col).is_some_and(starts));
        match hit {
            Some(col) => {
                let before = f;
                self.grid.set_focus(f.row, col);
                self.after_move(before, env);
                true
            }
            None => false,
        }
    }

    fn indicator(&self, env: &Env) -> Option<Indicator> {
        let max = self.max_y();
        if max <= 0.0 {
            return None;
        }
        let lay = env.layout;
        let total = max + self.view_h;
        Some(Indicator {
            start: (self.yscroll.value() / total).clamp(0.0, 1.0),
            size: (self.view_h / total).clamp(0.05, 1.0),
            track: Rect::new(lay.right() + 56.0, 220.0, 6.0, lay.h - 300.0),
        })
    }
}

impl HomeView {
    #[allow(clippy::too_many_arguments)]
    fn paint_apps(
        &mut self,
        st: &mut Stage,
        p: &mut Painter,
        lay: &Layout,
        ry: f32,
        grid_row: usize,
        focused: bool,
        (drift, reduced): ((f32, f32), bool),
    ) {
        let top = (ry - 80.0).max(NAV_BOTTOM);
        p.push_clip(Rect::new(
            0.0,
            top,
            lay.w,
            (ry - 80.0 + ROW_PITCH + 70.0 - top).max(0.0),
        ));
        p.text(
            96.0,
            ry - 66.0,
            "Apps",
            TextStyle::new(34.0, 700, crate::ui::txt(if focused { 1.0 } else { 0.72 }))
                .width(1200.0)
                .lines(1),
        );
        let (cw, ch, pitch) = self.pitch(grid_row);
        let sx = self.xscroll[grid_row].value();
        for ci in 0..self.apps.len() {
            let x = 96.0 + ci as f32 * pitch - sx;
            if x > lay.w + 40.0 || x + cw < -40.0 {
                continue;
            }
            let look = self.anim.look(grid_row, ci, reduced, drift);
            crate::app_tile::paint(st, p, &self.apps[ci], Rect::new(x, ry, cw, ch), look);
            let clip = Rect::new(0.0, top, lay.w, ROW_PITCH);
            self.hits
                .item(Rect::new(x, ry, cw, ch + 40.0), Some(clip), grid_row, ci);
        }
        p.pop_clip();
    }

    fn select(&mut self, env: &mut Env) -> Outcome {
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
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.fit(&lay);
        let full = lay.full;
        let base = self.base;
        self.backdrop.show(st, &self.hero, reduced);
        let drift = ui::drift_for(self.t, reduced);
        let accent = self.backdrop.paint(st, p, full, drift);
        p.snapshot_backdrop();
        let y = self.yscroll.value();
        let hero_a = (1.0 - y / ROW_PITCH).clamp(0.0, 1.0);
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
            INK.alpha(0.88),
            INK.alpha(0.0),
            90.0,
        );
        p.gradient(
            Rect::new(full.x, base - 280.0, full.w, full.bottom() - base + 280.0),
            0.0,
            INK.alpha(0.0),
            INK.alpha(0.55 + dim * 0.4),
            180.0,
        );
        p.gradient(
            Rect::new(full.x, full.y, full.w, 220.0),
            0.0,
            INK.alpha(0.55),
            INK.alpha(0.0),
            180.0,
        );

        self.hits.begin();
        ui::clock(p, &st.wall, &lay);

        if self.empty && self.loading {
            p.fill(Rect::new(96.0, 250.0, 760.0, 70.0), 14.0, paper(0.10));
            p.fill(Rect::new(96.0, 350.0, 520.0, 28.0), 10.0, paper(0.07));
            ui::skeleton_row(
                p,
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
            false,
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

        for ri in 0..self.total_rows() {
            let grid_row = ri + self.first_row;
            let ry = base - y + ri as f32 * ROW_PITCH;
            let focused = self.grid.focus().row == grid_row;
            if ry > full.bottom() + 40.0 || ry < -ROW_PITCH || (ry < NAV_BOTTOM && !focused) {
                continue;
            }
            if ri >= self.rows.len() {
                self.paint_apps(st, p, &lay, ry, grid_row, focused, (drift, reduced));
                continue;
            }
            let title = self.rows[ri].merged.title.clone();
            let top = (ry - 80.0).max(NAV_BOTTOM);
            p.push_clip(Rect::new(
                0.0,
                top,
                lay.w,
                (ry - 80.0 + ROW_PITCH + 70.0 - top).max(0.0),
            ));
            p.text(
                96.0,
                (ry - 66.0).max(NAV_BOTTOM),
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
                        if x > lay.w + 40.0 || x + cw < -40.0 {
                            continue;
                        }
                        let look = self.anim.look(grid_row, ci, reduced, drift);
                        ui::card(st, p, &b.item, Rect::new(x, ry, cw, ch), look);
                        let clip = Rect::new(0.0, top, lay.w, ROW_PITCH);
                        self.hits
                            .item(Rect::new(x, ry, cw, ch + 40.0), Some(clip), grid_row, ci);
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
