use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::Rect;
use tv_core::media::{MediaItem, MediaKind};
use tv_core::motion::{Tween, curve, spring_cfg, time};
use tv_render::{Painter, TextStyle};

use crate::app::Env;
use crate::data::Data;
use crate::stage::Stage;
use crate::ui::{self, Backdrop, FocusAnim, H, INK, W, paper};
use crate::view_home::Outcome;

pub const COLS: usize = 7;
const PITCH_X: f32 = 244.0;
const PITCH_Y: f32 = 400.0;
const CARD: (f32, f32) = (208.0, 312.0);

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
    out.sort_by_key(|a| a.0.title.to_lowercase());
    out
}

pub struct LibraryView {
    pub lib: Library,
    all: Vec<(MediaItem, String)>,
    pub filter: Filter,
    pub shown: Vec<usize>,
    pub grid: FocusGrid,
    pub anim: FocusAnim,
    pub backdrop: Backdrop,
    yscroll: Tween,
    appear: f32,
    t: f32,
    pub hide: Option<usize>,
    job: Option<crate::jobs::Job<Vec<(MediaItem, String)>>>,
    pub loading: bool,
}

impl LibraryView {
    pub fn new(lib: Library, data: &Data) -> LibraryView {
        let mut v = LibraryView {
            lib,
            all: Vec::new(),
            job: Some(data.library_job(lib)),
            loading: true,
            filter: Filter::Everything,
            shown: Vec::new(),
            grid: FocusGrid::new(vec![RowSpec::strip(1)]),
            anim: FocusAnim::new(),
            backdrop: Backdrop::default(),
            yscroll: Tween::new(0.0),
            appear: 0.0,
            t: 0.0,
            hide: None,
        };
        v.rebuild();
        v
    }

    pub fn open(&mut self, reduced: bool) {
        self.appear = if reduced { 10.0 } else { 0.0 };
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
        let rows = self.shown.len().div_ceil(COLS);
        let mut specs = vec![RowSpec::bar(self.lib.filters().len())];
        for r in 0..rows {
            specs.push(RowSpec::strip((self.shown.len() - r * COLS).min(COLS)));
        }
        let keep = self.filter_index();
        self.grid = FocusGrid::new(specs);
        self.grid.set_focus(if rows > 0 { 1 } else { 0 }, 0);
        if rows == 0 {
            self.grid.set_focus(0, keep);
        }
        self.anim = FocusAnim::new();
        self.anim.sync(&self.grid, true);
        self.yscroll.snap(0.0);
    }

    fn filter_index(&self) -> usize {
        self.lib
            .filters()
            .iter()
            .position(|(f, _)| *f == self.filter)
            .unwrap_or(0)
    }

    pub fn title_at(&self, index: usize) -> Option<String> {
        self.all.get(index).map(|(it, _)| it.title.clone())
    }

    pub fn item_at(&self, row: usize, col: usize) -> Option<&MediaItem> {
        let r = row.checked_sub(1)?;
        let i = *self.shown.get(r * COLS + col)?;
        self.all.get(i).map(|(it, _)| it)
    }

    pub fn card_rect(&self, row: usize, col: usize) -> Rect {
        let r = (row - 1) as f32;
        let rect = Rect::new(
            96.0 + col as f32 * PITCH_X,
            300.0 + r * PITCH_Y - self.yscroll.value(),
            CARD.0,
            CARD.1,
        );
        rect.scale_about_center(1.0 + 0.11 * self.anim.amt(row, col).clamp(0.0, 1.25))
    }

    fn retarget(&mut self, reduced: bool) {
        let f = self.grid.focus();
        let target = if f.row >= 2 {
            (f.row - 2) as f32 * PITCH_Y + 40.0
        } else {
            0.0
        };
        let dur = if reduced { 0.0 } else { time::SCROLL };
        self.yscroll.retarget(target, dur, curve::SCROLL);
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        let before = self.grid.focus();
        match self.grid.press(key) {
            Action::Moved => {
                let f = self.grid.focus();
                if f != before {
                    self.anim.moved_to(f);
                    self.anim.sync(&self.grid, false);
                }
                self.retarget(env.settings.reduced);
                Outcome::None
            }
            Action::Back => Outcome::Back,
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
        let _ = spring_cfg::FOCUS_SCALE;
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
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
        let drift = ui::drift_for(self.t, reduced);
        self.backdrop.paint(st, p, Rect::new(0.0, 0.0, W, H), drift);
        p.snapshot_backdrop();
        p.blurred_backdrop(Rect::new(0.0, 0.0, W, H), 0.0, 0.9);
        p.fill(Rect::new(0.0, 0.0, W, H), 0.0, INK.alpha(0.62));

        ui::glass(p, Rect::new(96.0, 44.0, 1180.0, 88.0), 44.0, 0.15);
        let tab = match self.lib {
            Library::Movies => 2,
            Library::Shows => 3,
            Library::All => 4,
        };
        ui::tab_bar(st, p, &FocusAnim::new(), None, 110.0, 48.0, tab);
        ui::clock(p, &st.wall, W - 96.0, 70.0);

        p.text(
            96.0,
            160.0,
            self.lib.title(),
            TextStyle::new(52.0, 700, crate::ui::txt(1.0)),
        );
        let mut x = 420.0;
        for (i, (_, label)) in self.lib.filters().iter().enumerate() {
            let style = TextStyle::new(28.0, 700, INK);
            let tw = st.r.measure_text(label, &style).width;
            let rect = Rect::new(x, 168.0, tw + 56.0, 56.0);
            let fa = self.anim.amt(0, i).clamp(0.0, 1.0);
            let on = i == self.filter_index();
            p.push_scale_about(rect.x + rect.w * 0.5, rect.y + 28.0, 1.0 + 0.08 * fa);
            if fa > 0.02 {
                p.glow(rect, 28.0, 30.0, paper(0.3 * fa));
            }
            let base = if on { 0.20 } else { 0.08 };
            p.fill(rect, 28.0, paper(base + (0.96 - base) * fa));
            let c = paper(if on { 1.0 } else { 0.75 }).mix(INK, fa);
            p.text(
                rect.x + 28.0,
                rect.y + 12.0,
                label,
                TextStyle::new(28.0, 700, c).width(tw + 4.0),
            );
            p.pop_transform();
            x += rect.w + 14.0;
        }
        let count = format!("{} titles", self.shown.len());
        p.text(
            W - 396.0,
            180.0,
            &count,
            TextStyle::new(28.0, 500, crate::ui::txt(0.6))
                .width(300.0)
                .align(tv_render::TextAlign::Right),
        );

        if self.loading {
            ui::skeleton_row(p, 96.0, 300.0, CARD.0, CARD.1, PITCH_X, COLS, self.t);
            return;
        }
        if self.shown.is_empty() {
            ui::message(
                p,
                96.0,
                360.0,
                "Nothing here yet.",
                "Add a source in Settings or pick another filter.",
            );
            return;
        }
        p.push_clip(Rect::new(0.0, 250.0, W, H - 250.0));
        for (i, idx) in self.shown.iter().enumerate() {
            let (r, c) = (i / COLS, i % COLS);
            let row = r + 1;
            let rect = Rect::new(
                96.0 + c as f32 * PITCH_X,
                300.0 + r as f32 * PITCH_Y - self.yscroll.value(),
                CARD.0,
                CARD.1,
            );
            if rect.bottom() < 240.0 || rect.y > H + 20.0 || self.hide == Some(i) {
                continue;
            }
            let delay = motion_delay(r, c);
            let a = tv_core::motion::curve::FADE_IN.at((self.appear - delay) / 0.3);
            let lift = (1.0 - a) * 36.0;
            p.push_alpha(a);
            p.push_translate(0.0, lift);
            let look = self.anim.look(row, c, reduced, drift);
            ui::card(st, p, &self.all[*idx].0, rect, look);
            p.pop_transform();
            p.pop_alpha();
        }
        p.pop_clip();
    }
}

fn motion_delay(r: usize, c: usize) -> f32 {
    tv_core::motion::stagger_delay(r * 2 + c)
}
