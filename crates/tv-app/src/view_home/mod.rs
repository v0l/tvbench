mod paint;
mod phone;

pub use phone::{Cell, Filter, Phone};

use glass_bench_core::focus::{Action, FocusGrid, Key, RowSpec};
use glass_bench_core::geom::Rect;
use glass_bench_core::scroll::{ScrollSnapshot, Scroller};
use glass_bench_render::{Painter, TextAlign};
use tv_core::apps::AppEntry;
use tv_core::media::{MediaId, MediaItem};

use tv_core::provider::RowRole;

use crate::app::Env;
use crate::data::{HomeRow, RowState};
use crate::layout::Layout;
use crate::page::{PageIo, PageSurface, scroll_by};
use crate::stage::Stage;
use crate::ui::{self, Backdrop, FocusAnim, ink};
use glass_bench_core::input::Point;
use glass_bench_core::router::{Hits, Reaction, Surface};
use glass_bench_core::scroll::FocusVia;

pub const ROW_PITCH: f32 = 470.0;
const ROW_LABEL: f32 = 60.0;
pub const RAIL_HEAD: f32 = 80.0;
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
    #[cfg(feature = "os")]
    OpenNetwork,
    OpenMetadata,
    OpenShare,
    OpenLogs,
    #[cfg(feature = "os")]
    OpenPower,
    OpenAbout(crate::view_about::Page),
    OpenFixMatch(Box<MediaItem>),
    OpenPlaybackOptions(Box<MediaItem>, MediaId),
    OpenChannels,
    PlayLive(MediaId),
    Go(crate::nav::Destination),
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
    pub fn refresh_items(
        &mut self,
        keys: &[String],
        fill: &dyn Fn(&mut MediaItem) -> bool,
    ) -> usize {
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
    xscroll: Vec<Scroller>,
    yscroll: Scroller,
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
    io: PageIo,
    phone: Option<Box<phone::Phone>>,
}

fn wide_row(r: &HomeRow) -> bool {
    matches!(r.merged.role, RowRole::ContinueWatching | RowRole::NextUp)
}

impl HomeView {
    pub fn loading() -> HomeView {
        HomeView::build(Vec::new(), Vec::new(), true)
    }

    pub fn restore_focus(
        &mut self,
        f: glass_bench_core::focus::Focus,
        hide: Option<(usize, usize)>,
    ) {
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
            xscroll: (0..n).map(|_| crate::ui::scroller()).collect(),
            yscroll: crate::ui::scroller(),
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
            hits: crate::ui::hits(),
            io: PageIo::default(),
            phone: None,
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
        self.anchor = crate::ui::scroll_anchor();
        self.base = base;
        self.fit_rows = lay.rows_fit();
        self.hero_dy = lay.hero_dy();
        if changed {
            self.sync_extents(false);
            let targets: Vec<f32> = (0..self.grid.row_count())
                .map(|r| self.x_target(r))
                .collect();
            for (t, v) in self.xscroll.iter_mut().zip(targets) {
                t.restore(ScrollSnapshot { offset: v });
            }
            let yt = self.y_target();
            self.yscroll.restore(ScrollSnapshot { offset: yt });
        }
    }

    fn sync_extents(&mut self, reduced: bool) {
        let view_w = self.view_w - 192.0;
        for r in self.first_row..self.xscroll.len().min(self.grid.row_count()) {
            let max = self.row_max_x(r);
            self.xscroll[r].set_reduced(reduced);
            self.xscroll[r].set_extent(max + view_w, view_w);
        }
        self.yscroll.set_reduced(reduced);
        self.yscroll.set_extent(self.y_spec().extent(), self.view_h);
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
        if r < self.first_row || self.total_rows() == 0 {
            return 0.0;
        }
        let (top, h) = self.row_box(r);
        tv_core::scroll::scroll_target(&self.y_spec(), top, h)
    }

    fn y_spec(&self) -> tv_core::scroll::ScrollSpec {
        let (top, h) = self.row_box(self.first_row + self.total_rows().max(1) - 1);
        tv_core::scroll::ScrollSpec::new(self.content_h(), self.view_h, self.anchor)
            .end_at_anchor()
            .last_row(top, h)
            .scroll_when_short()
    }

    fn retarget(&mut self, snap: bool, reduced: bool) {
        self.sync_extents(reduced);
        for r in 0..self.grid.row_count() {
            let target = self.x_target(r);
            if snap {
                self.xscroll[r].restore(ScrollSnapshot { offset: target });
            } else {
                self.xscroll[r].scroll_to(target);
            }
        }
        let yt = self.y_target();
        if snap {
            self.yscroll.restore(ScrollSnapshot { offset: yt });
        } else {
            self.yscroll.scroll_to(yt);
        }
    }

    pub fn card_rect(&self, row: usize, col: usize) -> Rect {
        let (cw, ch, pitch) = self.pitch(row);
        let ri = (row - self.first_row) as f32;
        let ry = self.base - self.yscroll.offset() + ri * ROW_PITCH;
        let x = 96.0 + col as f32 * pitch - self.xscroll[row].offset();
        let r = Rect::new(x, ry, cw, ch);
        r.scale_about_center(1.0 + 0.11 * self.anim.amt(row, col).clamp(0.0, 1.25))
    }

    pub fn press_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.fit(&env.layout);
        self.sync_phone(env);
        if self.phone.is_some() {
            return self.phone_key(key, env);
        }
        let before = self.grid.focus();
        let a = self.grid.press(key);
        match a {
            Action::Moved => {
                self.after_move(before, env.settings.reduced);
                Outcome::None
            }
            Action::Select => self.select(env),
            Action::Blocked(Key::Up) => Outcome::FocusMenu,
            Action::LongSelect | Action::Blocked(_) | Action::Back => Outcome::None,
        }
    }

    fn after_move(&mut self, before: glass_bench_core::focus::Focus, reduced: bool) {
        let f = self.grid.focus();
        if f != before {
            self.anim.moved_to(f);
            self.anim.sync(&self.grid, false);
        }
        if let Some(it) = self.item_at(f.row, f.col) {
            self.hero = it.clone();
        }
        self.retarget(false, reduced);
    }

    fn row_max_x(&self, row: usize) -> f32 {
        let (_, _, pitch) = self.pitch(row);
        let len = self.grid.rows()[row].len as f32;
        (len * pitch - 24.0 - (self.view_w - 192.0)).max(0.0)
    }
}

impl crate::nav::Screen for HomeView {
    fn grid(&self) -> &FocusGrid {
        match &self.phone {
            Some(p) => &p.page.grid,
            None => &self.grid,
        }
    }

    fn show_focus(&mut self, on: bool) {
        self.phone_show_focus(on);
        if on {
            self.anim.sync(&self.grid, false);
        } else {
            self.anim.blur(&self.grid);
        }
    }
}

impl Surface for HomeView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> bool {
        if self.phone.is_some() {
            return self.phone_focus_at(row, col, via);
        }
        let before = self.grid.focus();
        if !self.grid.focus_at(row, col) {
            return false;
        }
        if via == FocusVia::Key {
            self.after_move(before, self.io.env.reduced);
            return true;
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

    fn navigate(&mut self, n: glass_bench_core::focus::Nav) -> bool {
        if let Some(p) = &mut self.phone {
            return p.page.grid.navigate(n);
        }
        let before = self.grid.focus();
        let moved = self.grid.navigate(n);
        if moved {
            self.after_move(before, self.io.env.reduced);
        }
        moved
    }

    fn press(&mut self, key: Key) -> Reaction {
        self.io.press(key)
    }

    fn scroll(&mut self, at: Point, dx: f32, dy: f32, touch: bool) -> bool {
        if self.phone.is_some() {
            let scale = self.io.env.layout.scale;
            return self.phone_scroll(dy, touch, scale);
        }
        self.sync_extents(self.io.env.reduced);
        if dx.abs() > dy.abs() {
            let Some(row) = self.hits.row_at(at.y).filter(|r| *r >= self.first_row) else {
                return false;
            };
            return scroll_by(&mut self.xscroll[row], dx, touch);
        }
        scroll_by(&mut self.yscroll, dy, touch)
    }

    fn type_ahead(&mut self, c: char) -> bool {
        if self.phone.is_some() {
            return false;
        }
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
                self.after_move(before, self.io.env.reduced);
                true
            }
            None => false,
        }
    }
}

impl PageSurface for HomeView {
    fn io(&mut self) -> &mut PageIo {
        &mut self.io
    }

    fn apply_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press_key(key, env)
    }

    fn scroll_bar(&self, lay: &Layout) -> Option<(&Scroller, Rect)> {
        if self.phone.is_some() {
            return None;
        }
        Some((
            &self.yscroll,
            Rect::new(lay.right(), 220.0, 60.0, lay.h - 300.0),
        ))
    }
}
