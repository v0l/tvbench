mod phone;

pub use phone::Cell;

use glass_bench_core::focus::{Action, FocusGrid, Key, RowSpec};
use glass_bench_core::geom::Rect;
use glass_bench_core::motion::spring_cfg;
use glass_bench_core::scroll::{ScrollSnapshot, Scroller};
use glass_bench_render::{Painter, TextStyle};
use tv_core::media::{MediaItem, MediaKind};

use crate::app::Env;
use crate::data::Data;
use crate::layout::Layout;
use crate::page::{PageIo, PageSurface, scroll_by};
use crate::stage::Stage;
use crate::ui::{self, Backdrop, FocusAnim, ink, paper};
use crate::view_home::Outcome;
use glass_bench_core::input::Point;
use glass_bench_core::router::{Hits, Reaction, Surface};
use glass_bench_core::scroll::FocusVia;

pub const COLS: usize = 7;
pub const PITCH_X: f32 = 244.0;
pub const PITCH_Y: f32 = 400.0;
const HEADER_CLEARANCE: f32 = 290.0;
pub const CARD: (f32, f32) = (208.0, 312.0);

pub fn poster_scroll(
    view_h: f32,
    anchor: f32,
    content_h: f32,
    top: f32,
    height: f32,
    clearance: f32,
) -> f32 {
    let spec = tv_core::scroll::ScrollSpec::new(content_h, view_h, anchor)
        .end_at_anchor()
        .clearance(clearance);
    tv_core::scroll::scroll_target(&spec, top, height)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sort {
    #[default]
    Title,
    Year,
}

impl Sort {
    pub const ALL: [Sort; 2] = [Sort::Title, Sort::Year];

    pub fn label(self) -> &'static str {
        match self {
            Sort::Title => "A to Z",
            Sort::Year => "Newest",
        }
    }

    pub fn of(self, a: &MediaItem, b: &MediaItem) -> std::cmp::Ordering {
        match self {
            Sort::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            Sort::Year => b.year.cmp(&a.year),
        }
        .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    }
}

impl Library {
    pub fn sorts(self) -> Vec<(Sort, &'static str)> {
        Sort::ALL.into_iter().map(|s| (s, s.label())).collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Library {
    Movies,
    Shows,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    Everything,
    Anime,
    NoAnime,
}

impl Library {
    pub fn title(self) -> &'static str {
        match self {
            Library::Movies => "Movies",
            Library::Shows => "Shows",
            Library::All => "Library",
        }
    }

    fn keeps(self, k: &MediaKind) -> bool {
        match self {
            Library::Movies => *k == MediaKind::Movie,
            Library::Shows => matches!(k, MediaKind::Show | MediaKind::Anime),
            Library::All => matches!(
                k,
                MediaKind::Movie | MediaKind::Show | MediaKind::Anime | MediaKind::Album
            ),
        }
    }

    fn filters(self) -> Vec<(Filter, &'static str)> {
        match self {
            Library::Shows => vec![
                (Filter::Everything, "All shows"),
                (Filter::NoAnime, "Series"),
                (Filter::Anime, "Anime"),
            ],
            Library::All => vec![(Filter::Everything, "Everything"), (Filter::Anime, "Anime")],
            Library::Movies => vec![(Filter::Everything, "All movies")],
        }
    }
}

pub fn load_blocking(
    data: &Data,
    ctx: &tv_core::provider::Ctx,
    lib: Library,
) -> Vec<(MediaItem, String)> {
    let mut seen: Vec<tv_core::media::MediaId> = Vec::new();
    let mut out = Vec::new();
    for row in data.home_rows_blocking(ctx) {
        if let crate::data::RowState::Ready(items) = row.state {
            for b in items {
                if lib.keeps(&b.item.kind) && !seen.contains(&b.item.id) {
                    seen.push(b.item.id.clone());
                    out.push((b.item, b.badge));
                }
            }
        }
    }
    out.sort_by(|a, b| Sort::default().of(&a.0, &b.0));
    out
}

pub struct LibraryView {
    pub lib: Library,
    all: Vec<(MediaItem, String)>,
    pub filter: Filter,
    pub sort: Sort,
    pub shown: Vec<usize>,
    pub grid: FocusGrid,
    pub anim: FocusAnim,
    pub backdrop: Backdrop,
    yscroll: Scroller,
    appear: f32,
    t: f32,
    pub hide: Option<usize>,
    job: Option<crate::jobs::Job<Vec<(MediaItem, String)>>>,
    pub loading: bool,
    pub cols: usize,
    x0: f32,
    view_w: f32,
    view_h: f32,
    anchor: f32,
    hits: Hits,
    io: PageIo,
    phone: Option<Box<phone::Phone>>,
}

impl LibraryView {
    pub fn new(lib: Library, data: &Data) -> LibraryView {
        let mut v = LibraryView {
            lib,
            all: Vec::new(),
            job: Some(data.library_job(lib)),
            loading: true,
            filter: Filter::Everything,
            sort: Sort::default(),
            shown: Vec::new(),
            grid: FocusGrid::new(vec![RowSpec::strip(1)]),
            anim: FocusAnim::new(),
            backdrop: Backdrop::default(),
            yscroll: crate::ui::scroller(),
            appear: 0.0,
            t: 0.0,
            hide: None,
            cols: COLS,
            x0: 96.0,
            view_w: 1920.0,
            view_h: 1080.0,
            anchor: tv_core::scroll::ANCHOR,
            hits: crate::ui::hits(),
            io: PageIo::default(),
            phone: None,
        };
        v.rebuild();
        v
    }

    pub fn open(&mut self, reduced: bool) {
        self.appear = if reduced { 10.0 } else { 0.0 };
    }

    pub fn fit(&mut self, lay: &Layout) {
        self.x0 = lay.col_x();
        self.view_w = lay.w;
        self.view_h = lay.h;
        self.anchor = crate::ui::scroll_anchor();
        let cols = lay.poster_cols(CARD.0, PITCH_X);
        if cols != self.cols {
            let f = self.grid.focus();
            let flat = f.row.checked_sub(1).map(|r| r * self.cols + f.col);
            self.cols = cols;
            self.rebuild();
            if let Some(i) = flat {
                let i = i.min(self.shown.len().saturating_sub(1));
                if !self.shown.is_empty() {
                    self.grid.set_focus(i / cols + 1, i % cols);
                    self.anim.sync(&self.grid, true);
                }
            }
            self.retarget(true);
            self.yscroll.restore(self.yscroll.snapshot());
        }
    }

    pub fn sort_choice(&self) -> usize {
        Sort::ALL.iter().position(|s| *s == self.sort).unwrap_or(0)
    }

    pub fn choose_sort(&mut self, index: usize) {
        if let Some(sort) = Sort::ALL.get(index)
            && *sort != self.sort
        {
            self.sort = *sort;
            self.all.sort_by(|a, b| self.sort.of(&a.0, &b.0));
            self.rebuild();
        }
    }

    pub fn filter_choice(&self) -> usize {
        self.filter_index()
    }

    pub fn choose_filter(&mut self, index: usize) {
        if let Some((f, _)) = self.lib.filters().get(index)
            && *f != self.filter
        {
            self.filter = *f;
            self.rebuild();
        }
    }

    pub fn slot_index(&self, row: usize, col: usize) -> usize {
        (row - 1) * self.cols + col
    }

    fn rebuild(&mut self) {
        self.shown = self
            .all
            .iter()
            .enumerate()
            .filter(|(_, (it, _))| match self.filter {
                Filter::Everything => true,
                Filter::Anime => it.kind == MediaKind::Anime,
                Filter::NoAnime => it.kind != MediaKind::Anime,
            })
            .map(|(i, _)| i)
            .collect();
        let cols = self.cols;
        let rows = self.shown.len().div_ceil(cols);
        let mut specs = vec![RowSpec::bar(self.lib.filters().len())];
        for r in 0..rows {
            specs.push(RowSpec::strip((self.shown.len() - r * cols).min(cols)));
        }
        let keep = self.filter_index();
        self.grid = FocusGrid::new(specs);
        self.grid.set_focus(if rows > 0 { 1 } else { 0 }, 0);
        if rows == 0 {
            self.grid.set_focus(0, keep);
        }
        self.anim = FocusAnim::new();
        self.anim.sync(&self.grid, true);
        self.yscroll.restore(ScrollSnapshot { offset: 0.0 });
    }

    pub(crate) fn filter_index(&self) -> usize {
        self.lib
            .filters()
            .iter()
            .position(|(f, _)| *f == self.filter)
            .unwrap_or(0)
    }

    pub fn title_at(&self, index: usize) -> Option<String> {
        self.all.get(index).map(|(it, _)| it.title.clone())
    }

    pub fn shown_len(&self) -> usize {
        self.shown.len()
    }

    pub fn refresh_items(
        &mut self,
        keys: &[String],
        fill: &dyn Fn(&mut MediaItem) -> bool,
    ) -> usize {
        let mut n = 0;
        for (item, _) in &mut self.all {
            if keys.iter().any(|k| *k == item.id.to_string()) && fill(item) {
                n += 1;
            }
        }
        n
    }

    pub fn visible_items(&self) -> Vec<MediaItem> {
        let f = self.grid.focus();
        let first = f.row.saturating_sub(3).max(1);
        let mut out = Vec::new();
        for row in first..first + 7 {
            for col in 0..self.cols_now() {
                if let Some(it) = self.item_at(row, col) {
                    out.push(it.clone());
                }
            }
        }
        out
    }

    pub fn all_items(&self) -> Vec<MediaItem> {
        self.all.iter().map(|(i, _)| i.clone()).collect()
    }

    fn cols_now(&self) -> usize {
        match &self.phone {
            Some(p) => p.cols,
            None => self.cols,
        }
    }

    pub fn item_at(&self, row: usize, col: usize) -> Option<&MediaItem> {
        let r = row.checked_sub(1)?;
        let i = *self.shown.get(r * self.cols_now() + col)?;
        self.all.get(i).map(|(it, _)| it)
    }

    pub fn card_rect(&self, row: usize, col: usize) -> Rect {
        let r = (row - 1) as f32;
        let rect = Rect::new(
            self.x0 + col as f32 * PITCH_X,
            300.0 + r * PITCH_Y - self.yscroll.offset(),
            CARD.0,
            CARD.1,
        );
        rect.scale_about_center(1.0 + 0.11 * self.anim.amt(row, col).clamp(0.0, 1.25))
    }

    fn content_h(&self) -> f32 {
        let rows = self.shown.len().div_ceil(self.cols);
        300.0 + rows as f32 * PITCH_Y + 40.0
    }

    fn retarget(&mut self, reduced: bool) {
        let f = self.grid.focus();
        let target = if f.row > 1 {
            poster_scroll(
                self.view_h,
                self.anchor,
                self.content_h(),
                300.0 + (f.row - 1) as f32 * PITCH_Y,
                CARD.1 + 60.0,
                HEADER_CLEARANCE,
            )
        } else {
            0.0
        };
        self.sync_extent(reduced);
        self.yscroll.scroll_to(target);
    }

    fn sync_extent(&mut self, reduced: bool) {
        self.yscroll.set_reduced(reduced);
        let spec = tv_core::scroll::ScrollSpec::new(self.content_h(), self.view_h, self.anchor)
            .end_at_anchor();
        self.yscroll.set_extent(spec.extent(), self.view_h);
    }

    fn after_move(&mut self, before: glass_bench_core::focus::Focus, reduced: bool) {
        self.anim.follow(&self.grid, before);
        self.retarget(reduced);
    }

    pub fn press_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        if self.phone.is_some() {
            return self.phone_key(key, env);
        }
        self.fit(&env.layout);
        let before = self.grid.focus();
        match self.grid.press(key) {
            Action::Moved => {
                self.after_move(before, env.settings.reduced);
                Outcome::None
            }
            Action::Blocked(Key::Up) => Outcome::FocusMenu,
            Action::Select => {
                let f = self.grid.focus();
                if f.row == 0 {
                    if let Some((flt, _)) = self.lib.filters().get(f.col)
                        && *flt != self.filter
                    {
                        self.filter = *flt;
                        self.rebuild();
                        self.grid.set_focus(0, f.col);
                        self.anim.sync(&self.grid, true);
                    }
                    return Outcome::None;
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
            _ => Outcome::None,
        }
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        if let Some(job) = &mut self.job
            && let Some(items) = job.poll()
        {
            self.all = items;
            self.job = None;
            self.loading = false;
            self.appear = if env.settings.reduced { 10.0 } else { 0.0 };
            self.all.sort_by(|a, b| self.sort.of(&a.0, &b.0));
            self.rebuild();
        } else if self.job.as_ref().map(|j| !j.is_pending()).unwrap_or(false) {
            self.job = None;
            self.loading = false;
        }
        self.t += dt;
        self.appear += dt;
        self.anim.step(dt, env.settings.reduced);
        self.yscroll.step(dt);
        self.backdrop.step(dt);
        if let Some(p) = &mut self.phone {
            p.page.step(dt);
        }
        let _ = spring_cfg::FOCUS_SCALE;
    }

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

impl crate::nav::Screen for LibraryView {
    fn grid(&self) -> &FocusGrid {
        match &self.phone {
            Some(p) => &p.page.grid,
            None => &self.grid,
        }
    }

    fn show_focus(&mut self, on: bool) {
        if let Some(p) = &mut self.phone {
            p.page.lit &= on;
        }
        if on {
            self.anim.sync(&self.grid, false);
        } else {
            self.anim.blur(&self.grid);
        }
    }
}

impl Surface for LibraryView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> bool {
        if let Some(moved) = self.phone_focus_at(row, col, via) {
            return moved;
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

    fn scroll(&mut self, _at: Point, _dx: f32, dy: f32, touch: bool) -> bool {
        if let Some(p) = &mut self.phone {
            return p.page.scroll_by(dy, touch, self.io.env.layout.scale);
        }
        self.sync_extent(self.io.env.reduced);
        scroll_by(&mut self.yscroll, dy, touch)
    }

    fn type_ahead(&mut self, c: char) -> bool {
        if self.phone.is_some() {
            return false;
        }
        let n = self.shown.len();
        if n == 0 {
            return false;
        }
        let f = self.grid.focus();
        let cur = f
            .row
            .checked_sub(1)
            .map(|r| r * self.cols + f.col)
            .unwrap_or(0);
        let hit = (1..=n).map(|d| (cur + d) % n).find(|i| {
            self.all
                .get(self.shown[*i])
                .is_some_and(|(it, _)| it.title.to_lowercase().starts_with(c))
        });
        let Some(i) = hit else {
            return false;
        };
        let before = f;
        self.grid.set_focus(i / self.cols + 1, i % self.cols);
        self.after_move(before, self.io.env.reduced);
        true
    }
}

impl PageSurface for LibraryView {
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
            Rect::new(lay.right(), 260.0, 60.0, self.view_h - 340.0),
        ))
    }
}

fn motion_delay(r: usize, c: usize) -> f32 {
    glass_bench_core::motion::stagger_delay(r * 2 + c)
}
