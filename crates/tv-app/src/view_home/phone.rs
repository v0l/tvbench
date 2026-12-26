use glass_bench_core::focus::{Action, FocusGrid, Key, RowSpec};
use glass_bench_core::geom::Rect;
use glass_bench_core::scroll::{FocusVia, ScrollSnapshot, Scroller};
use glass_bench_render::Painter;
use glass_bench_ui::{Fx, Icon, Look, Skin, Stack, Surface, SurfaceStyle, Tone};
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Tree};
use tv_core::media::{MediaItem, MediaKind};
use tv_core::provider::RowRole;

use super::{HomeView, Outcome};
use crate::app::Env;
use crate::data::{HomeRow, RowState};
use crate::layout::PhoneScreen;
use crate::nav::Destination;
use crate::page::scroll_by;
use crate::pane::Pane;
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui;

const PAD: f32 = 16.0;
const CELL_GAP: f32 = 10.0;
const CELL_MIN_W: f32 = 104.0;
const POSTER_ASPECT: f32 = 1.5;
const RESUME_H: f32 = 210.0;
const TOUCH: f32 = 48.0;
const LINK_W: f32 = 72.0;
const FAB: f32 = 60.0;
const SETTINGS_W: f32 = 92.0;
const CHIP_W: [f32; 4] = [56.0, 86.0, 82.0, 66.0];
const CHIP_GAP: f32 = 8.0;
const TITLE_W: f32 = 96.0;
const ONE_ROW_W: f32 = 600.0;
const CAPTION_H: f32 = 40.0;
const CARD_RADIUS: f32 = 14.0;
const TALL: f32 = 1_000_000.0;
const PAGE: Id = Id::new("phone-page");
const RESUME_ART: Id = Id::new("phone-resume-art");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Movies,
    Shows,
    Live,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Movies, Filter::Shows, Filter::Live];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Movies => "Movies",
            Filter::Shows => "Shows",
            Filter::Live => "Live",
        }
    }

    fn keeps(self, kind: &MediaKind) -> bool {
        match self {
            Filter::All => true,
            Filter::Movies => *kind == MediaKind::Movie,
            Filter::Shows => matches!(
                kind,
                MediaKind::Show | MediaKind::Season | MediaKind::Episode | MediaKind::Anime
            ),
            Filter::Live => false,
        }
    }

    fn library(self) -> Destination {
        match self {
            Filter::Movies => Destination::Movies,
            Filter::Shows => Destination::Shows,
            Filter::Live => Destination::Live,
            Filter::All => Destination::Library,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Settings,
    Filter(Filter),
    SeeAll,
    Resume,
    Details,
    LibraryAll,
    Item(usize, usize),
    App(usize),
    Search,
}

impl Cell {
    fn id(self) -> Id {
        match self {
            Cell::Settings => Id::new("phone-settings"),
            Cell::Filter(f) => Id::new("phone-filter").index(f as u32),
            Cell::SeeAll => Id::new("phone-see-all"),
            Cell::Resume => Id::new("phone-resume"),
            Cell::Details => RESUME_ART,
            Cell::LibraryAll => Id::new("phone-library"),
            Cell::Item(r, i) => Id::new("phone-item").index(r as u32).index(i as u32),
            Cell::App(i) => Id::new("phone-app").index(i as u32),
            Cell::Search => Id::new("phone-search"),
        }
    }
}

struct Model {
    cols: usize,
    resume: Option<(usize, usize)>,
    more_resume: Vec<(usize, usize)>,
    grid: Vec<(usize, usize)>,
    cells: Vec<Vec<Cell>>,
}

fn entries(rows: &[HomeRow], roles: &[RowRole], filter: Filter) -> Vec<(usize, usize)> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for role in roles {
        for (r, row) in rows.iter().enumerate() {
            let RowState::Ready(items) = &row.state else {
                continue;
            };
            if row.merged.role != *role {
                continue;
            }
            for (i, b) in items.iter().enumerate() {
                if filter.keeps(&b.item.kind) && !seen.contains(&b.item.id) {
                    seen.push(b.item.id.clone());
                    out.push((r, i));
                }
            }
        }
    }
    out
}

fn item(rows: &[HomeRow], at: (usize, usize)) -> Option<&MediaItem> {
    match &rows.get(at.0)?.state {
        RowState::Ready(v) => v.get(at.1).map(|b| &b.item),
        _ => None,
    }
}

impl Model {
    fn new(view: &HomeView, filter: Filter, all_resume: bool, width: f32) -> Model {
        let cols = ((width + CELL_GAP) / (CELL_MIN_W + CELL_GAP))
            .floor()
            .max(2.0) as usize;
        let mut resume = entries(
            &view.rows,
            &[RowRole::ContinueWatching, RowRole::NextUp],
            filter,
        );
        let first = (!resume.is_empty()).then(|| resume.remove(0));
        let grid = entries(&view.rows, &[RowRole::Latest, RowRole::Collection], filter);
        let mut cells = vec![vec![Cell::Settings], Filter::ALL.map(Cell::Filter).to_vec()];
        if first.is_some() {
            if !resume.is_empty() {
                cells.push(vec![Cell::SeeAll]);
            }
            cells.push(vec![Cell::Details]);
            cells.push(vec![Cell::Resume]);
        }
        if all_resume {
            for line in resume.chunks(cols) {
                cells.push(line.iter().map(|&(r, i)| Cell::Item(r, i)).collect());
            }
        }
        if !view.empty {
            cells.push(vec![Cell::LibraryAll]);
            for line in grid.chunks(cols) {
                cells.push(line.iter().map(|&(r, i)| Cell::Item(r, i)).collect());
            }
        }
        let apps: Vec<Cell> = (0..view.apps.len()).map(Cell::App).collect();
        for line in apps.chunks(cols) {
            cells.push(line.to_vec());
        }
        cells.push(vec![Cell::Search]);
        Model {
            cols,
            resume: first,
            more_resume: if all_resume { resume } else { Vec::new() },
            grid,
            cells,
        }
    }

    fn cell(&self, row: usize, col: usize) -> Option<Cell> {
        self.cells.get(row)?.get(col).copied()
    }

    fn start(&self) -> (usize, usize) {
        let find = |want: fn(&Cell) -> bool| {
            self.cells
                .iter()
                .position(|r| r.first().is_some_and(want))
                .map(|r| (r, 0))
        };
        find(|c| *c == Cell::Resume)
            .or_else(|| find(|c| matches!(c, Cell::Item(..))))
            .unwrap_or((0, 0))
    }
}

pub struct Phone {
    pub filter: Filter,
    all_resume: bool,
    pub(super) grid: FocusGrid,
    pub(super) scroll: Scroller,
    pub(super) screen: PhoneScreen,
    lens: Vec<usize>,
    targets: Vec<(Cell, Rect)>,
    reveal: bool,
    keyed: bool,
    pane: Pane,
    fixed: Pane,
}

impl Phone {
    pub(super) fn new(screen: PhoneScreen) -> Phone {
        Phone {
            filter: Filter::All,
            all_resume: false,
            grid: FocusGrid::new(vec![RowSpec::strip(1)]),
            scroll: crate::ui::scroller(),
            screen,
            lens: Vec::new(),
            targets: Vec::new(),
            reveal: false,
            keyed: false,
            pane: Pane::new(),
            fixed: Pane::new(),
        }
    }

    pub(super) fn step(&mut self, dt: f32) {
        self.scroll.step(dt);
        self.pane.step(dt);
        self.fixed.step(dt);
    }

    fn inner_w(&self) -> f32 {
        let s = &self.screen;
        (s.width - s.safe[0] - s.safe[2] - PAD * 2.0).max(CELL_MIN_W)
    }

    fn sync(&mut self, view: &HomeView) -> Model {
        let model = Model::new(view, self.filter, self.all_resume, self.inner_w());
        let lens: Vec<usize> = model.cells.iter().map(Vec::len).collect();
        if lens != self.lens {
            let old = (!self.lens.is_empty()).then(|| self.grid.focus());
            self.grid = FocusGrid::new(lens.iter().map(|&n| RowSpec::strip(n)).collect());
            let (row, col) = match old {
                Some(f) if f.row < lens.len() => (f.row, f.col),
                _ => model.start(),
            };
            self.grid.set_focus(row, col);
            self.lens = lens;
        }
        model
    }

    fn choose(&mut self, filter: Filter) {
        self.filter = filter;
        self.all_resume = false;
        self.scroll.restore(ScrollSnapshot { offset: 0.0 });
    }
}

fn look() -> Look {
    let mut look = ui::look();
    look.theme.type_scale.button = 14.0;
    let fill = |a| {
        Stack::new().with(Fx::Fill {
            tone: Tone::Paper,
            a,
        })
    };
    look.set(
        Surface::Pill,
        SurfaceStyle::new(fill(0.09))
            .active(fill(0.95))
            .focus(fill(0.95)),
    );
    look
}

fn card_skin() -> Skin {
    let mut s = ui::skin();
    let c = &mut s.theme.card;
    c.chip_size = 10.0;
    c.chip_height = 20.0;
    c.chip_pad = 6.0;
    c.chip_inset = 7.0;
    c.chip_text_dy = 3.0;
    c.progress_inset = 8.0;
    c.progress_bottom = 8.0;
    c.progress_height = 4.0;
    c.progress_fade_height = 32.0;
    c.rest_shadow_blur = 8.0;
    c.rest_shadow_dy = 3.0;
    c.edge_ring_width = 2.0;
    s
}

fn label(t: &mut Tree, text: &str, size: f32, w: f32) {
    t.label(text)
        .role(Role::Title)
        .text_size(size)
        .w(w)
        .h((size * 1.45).ceil())
        .wrap_lines(1);
}

fn soft(t: &mut Tree, text: &str, size: f32, w: f32) {
    t.label(text)
        .role(Role::Hint)
        .dim()
        .text_size(size)
        .w(w)
        .h((size * 1.45).ceil())
        .wrap_lines(1);
}

fn button(t: &mut Tree, cell: Cell, text: &str, w: f32, h: f32, on: bool, focus: Option<Cell>) {
    let b = t.button(cell.id(), text).size(w, h).flex(0.0).selected(on);
    let b = if matches!(cell, Cell::SeeAll | Cell::LibraryAll) {
        b.surface_none()
    } else {
        b
    };
    if focus != Some(cell) {
        b.passive();
    }
}

fn heading(t: &mut Tree, title: &str, link: Option<(Cell, &str)>, w: f32, focus: Option<Cell>) {
    t.row().w(w).h(TOUCH).gap(Space::None).align(Align::Center);
    let link_w = if link.is_some() { LINK_W } else { 0.0 };
    label(t, title, 19.0, w - link_w);
    if let Some((cell, text)) = link {
        button(t, cell, text, LINK_W, TOUCH, false, focus);
    }
    t.end();
}

fn space(t: &mut Tree, h: f32) {
    t.spacer().h(h).flex(0.0);
}

fn art(t: &mut Tree, cell: Cell, w: f32, h: f32, focus: Option<Cell>) {
    let b = t.custom(cell.id(), w, h).flex(0.0);
    if focus == Some(cell) {
        b.focusable();
    }
}

fn posters(
    t: &mut Tree,
    view: &HomeView,
    m: &Model,
    list: &[(usize, usize)],
    w: f32,
    f: Option<Cell>,
) {
    let cw = (w - CELL_GAP * (m.cols as f32 - 1.0)) / m.cols as f32;
    for line in list.chunks(m.cols) {
        t.row().w(w).gap(Space::None).align(Align::Start);
        for (n, &at) in line.iter().enumerate() {
            let Some(it) = item(&view.rows, at) else {
                continue;
            };
            if n > 0 {
                t.spacer().w(CELL_GAP).flex(0.0);
            }
            t.col().w(cw).gap(Space::None).flex(0.0);
            art(t, Cell::Item(at.0, at.1), cw, cw * POSTER_ASPECT, f);
            space(t, 4.0);
            label(t, &it.title, 12.0, cw);
            let year = it.year.map(|y| y.to_string()).unwrap_or_default();
            soft(t, &year, 11.0, cw);
            t.end();
        }
        t.end();
        space(t, CELL_GAP);
    }
}

fn resume(t: &mut Tree, it: &MediaItem, w: f32, focus: Option<Cell>) {
    let inner = w - PAD * 2.0;
    t.stack().w(w).h(RESUME_H).flex(0.0);
    art(t, Cell::Details, w, RESUME_H, focus);
    t.col()
        .w(w)
        .h(RESUME_H)
        .gap(Space::None)
        .align(Align::Start);
    space(t, 44.0);
    t.spacer();
    let inset = |t: &mut Tree| {
        t.row().w(w).gap(Space::None).align(Align::Center);
        t.spacer().w(PAD).flex(0.0);
    };
    inset(t);
    label(t, &it.title, 24.0, inner);
    t.end();
    let left = it
        .runtime_secs
        .zip(it.resume_secs)
        .map(|(all, at)| crate::live::left_text(i64::from(all.saturating_sub(at))))
        .unwrap_or_else(|| {
            it.next_up
                .clone()
                .map(|n| format!("Next {n}"))
                .unwrap_or_default()
        });
    let meta = [it.meta_line(), left]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   ");
    inset(t);
    soft(t, &meta, 12.0, inner);
    t.end();
    space(t, 6.0);
    inset(t);
    t.progress(it.progress().unwrap_or(0.0)).w(inner).h(5.0);
    t.end();
    space(t, 10.0);
    inset(t);
    button(t, Cell::Resume, "Resume", 124.0, TOUCH, true, focus);
    t.end();
    space(t, 12.0);
    t.end();
    t.end();
}

fn messages(view: &HomeView, env: &Env) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let tv_core::network::NetworkStatus::Down(why) = env.network {
        out.push((
            "No network.".to_string(),
            format!("{}. Waiting for it.", why.detail()),
        ));
    }
    if view.loading {
        out.push(("Loading".to_string(), String::new()));
    } else if view.empty && out.is_empty() {
        if view.problems.is_empty() {
            out.push((
                "No sources yet.".to_string(),
                "Open Settings to add a source.".to_string(),
            ));
        } else {
            out.push((
                "Sources could not be reached.".to_string(),
                view.problems.join(". "),
            ));
        }
    }
    for row in &view.rows {
        if let RowState::Failed(e) = &row.state {
            out.push((
                format!("{} could not load", row.merged.title),
                e.to_string(),
            ));
        }
    }
    out
}

fn chips(t: &mut Tree, w: f32, filter: Filter, focus: Option<Cell>) {
    let fit = ((w - CHIP_GAP * 3.0) / CHIP_W.iter().sum::<f32>()).min(1.0);
    for (n, f) in Filter::ALL.into_iter().enumerate() {
        if n > 0 {
            t.spacer().w(CHIP_GAP).flex(0.0);
        }
        let cw = CHIP_W[n] * fit;
        button(t, Cell::Filter(f), f.label(), cw, TOUCH, f == filter, focus);
    }
}

#[allow(clippy::too_many_arguments)]
fn page(
    t: &mut Tree,
    view: &HomeView,
    m: &Model,
    notes: &[(String, String)],
    filter: Filter,
    all_resume: bool,
    w: f32,
    focus: Option<Cell>,
) {
    t.col()
        .id(PAGE)
        .w(w)
        .gap(Space::None)
        .align(Align::Start)
        .align_self(Align::Start, Align::Start);
    space(t, 8.0);
    let wide = w >= ONE_ROW_W;
    t.row().w(w).h(TOUCH).gap(Space::None).align(Align::Center);
    let chips_w = CHIP_W.iter().sum::<f32>() + CHIP_GAP * 3.0;
    if wide {
        label(t, "tvbench", 17.0, TITLE_W);
        chips(t, chips_w, filter, focus);
        t.spacer().w(w - TITLE_W - chips_w - SETTINGS_W).flex(0.0);
    } else {
        label(t, "tvbench", 17.0, w - SETTINGS_W);
    }
    button(
        t,
        Cell::Settings,
        "Settings",
        SETTINGS_W,
        TOUCH,
        false,
        focus,
    );
    t.end();
    if !wide {
        space(t, 10.0);
        t.row().w(w).h(TOUCH).gap(Space::None).align(Align::Center);
        chips(t, w, filter, focus);
        t.end();
    }
    space(t, if wide { 8.0 } else { 14.0 });
    for (title, hint) in notes {
        label(t, title, 17.0, w);
        t.label(hint)
            .role(Role::Hint)
            .text_size(13.0)
            .w(w)
            .wrap_lines(3);
        space(t, 12.0);
    }
    if let Some(it) = m.resume.and_then(|at| item(&view.rows, at)) {
        let more = m.cells.iter().any(|r| r.first() == Some(&Cell::SeeAll));
        let text = if all_resume { "Less" } else { "See all" };
        let link = more.then_some((Cell::SeeAll, text));
        heading(t, "Pick up where you left", link, w, focus);
        space(t, 4.0);
        resume(t, it, w, focus);
        space(t, 14.0);
        posters(t, view, m, &m.more_resume, w, focus);
    }
    if !view.empty {
        heading(
            t,
            "Recently added",
            Some((Cell::LibraryAll, "All")),
            w,
            focus,
        );
        space(t, 4.0);
        if m.grid.is_empty() {
            soft(t, "Nothing new here yet.", 13.0, w);
        }
        posters(t, view, m, &m.grid, w, focus);
    }
    if !view.apps.is_empty() {
        heading(t, "Apps", None, w, focus);
        let cw = (w - CELL_GAP * (m.cols as f32 - 1.0)) / m.cols as f32;
        for (line, apps) in view.apps.chunks(m.cols).enumerate() {
            t.row().w(w).gap(Space::None);
            for (n, a) in apps.iter().enumerate() {
                if n > 0 {
                    t.spacer().w(CELL_GAP).flex(0.0);
                }
                button(
                    t,
                    Cell::App(line * m.cols + n),
                    &a.name,
                    cw,
                    TOUCH,
                    false,
                    focus,
                );
            }
            t.end();
            space(t, CELL_GAP);
        }
    }
    space(t, FAB + PAD * 2.0 + CAPTION_H);
    t.end();
}

impl HomeView {
    pub(super) fn sync_phone(&mut self, env: &Env) {
        let size = (
            env.layout.w * env.layout.scale,
            env.layout.h * env.layout.scale,
        );
        match (env.screen.phone(size.0, size.1), &mut self.phone) {
            (Some(screen), Some(p)) => p.screen = screen,
            (Some(screen), None) => {
                log::info!("home layout phone {screen:?}");
                self.phone = Some(Box::new(Phone::new(screen)));
            }
            (None, Some(_)) => {
                log::info!("home layout tv {}x{}", size.0, size.1);
                self.phone = None;
            }
            (None, None) => {}
        }
    }

    pub fn take_phone(&mut self) -> Option<Box<Phone>> {
        self.phone.take()
    }

    pub fn put_phone(&mut self, phone: Option<Box<Phone>>) {
        self.phone = phone;
    }

    pub fn is_phone(&self) -> bool {
        self.phone.is_some()
    }

    pub fn phone_filter(&self) -> Option<Filter> {
        self.phone.as_ref().map(|p| p.filter)
    }

    pub fn phone_targets(&self) -> &[(Cell, Rect)] {
        self.phone
            .as_ref()
            .map(|p| p.targets.as_slice())
            .unwrap_or(&[])
    }

    pub(super) fn phone_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        let Some(mut phone) = self.phone.take() else {
            return Outcome::None;
        };
        let model = phone.sync(self);
        phone.keyed = true;
        let out = match phone.grid.press(key) {
            Action::Moved => {
                phone.reveal = true;
                Outcome::None
            }
            Action::Select => {
                let f = phone.grid.focus();
                match model.cell(f.row, f.col) {
                    Some(cell) => self.phone_select(&mut phone, cell, env),
                    None => Outcome::None,
                }
            }
            Action::LongSelect | Action::Blocked(_) | Action::Back => Outcome::None,
        };
        self.phone = Some(phone);
        out
    }

    fn phone_select(&mut self, phone: &mut Phone, cell: Cell, env: &Env) -> Outcome {
        let k = phone.screen.density / env.layout.scale;
        let from = phone
            .targets
            .iter()
            .find(|(c, _)| *c == cell)
            .map(|(_, r)| Rect::new(r.x * k, r.y * k, r.w * k, r.h * k))
            .unwrap_or_default();
        let model = phone.sync(self);
        let f = phone.grid.focus();
        let details = |it: &MediaItem| Outcome::OpenDetails {
            item: Box::new(it.clone()),
            from,
            slot: (f.row, f.col),
        };
        match cell {
            Cell::Settings => Outcome::Go(Destination::Settings),
            Cell::Search => Outcome::Go(Destination::Search),
            Cell::LibraryAll => Outcome::Go(phone.filter.library()),
            Cell::Filter(Filter::Live) => Outcome::Go(Destination::Live),
            Cell::Filter(filter) => {
                phone.choose(filter);
                Outcome::None
            }
            Cell::SeeAll => {
                phone.all_resume = !phone.all_resume;
                Outcome::None
            }
            Cell::Resume => model
                .resume
                .and_then(|at| item(&self.rows, at))
                .map(|it| Outcome::Play(it.id.clone()))
                .unwrap_or(Outcome::None),
            Cell::Details => model
                .resume
                .and_then(|at| item(&self.rows, at))
                .map(details)
                .unwrap_or(Outcome::None),
            Cell::Item(r, i) => item(&self.rows, (r, i))
                .map(details)
                .unwrap_or(Outcome::None),
            Cell::App(i) => self
                .apps
                .get(i)
                .map(|a| Outcome::OpenApp(a.id.clone()))
                .unwrap_or(Outcome::None),
        }
    }

    pub(super) fn phone_focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> bool {
        let Some(phone) = &mut self.phone else {
            return false;
        };
        let moved = phone.grid.focus_at(row, col);
        if moved && via == FocusVia::Key {
            phone.reveal = true;
        }
        moved
    }

    pub(super) fn phone_scroll(&mut self, dy: f32, touch: bool, design_scale: f32) -> bool {
        let Some(phone) = &mut self.phone else {
            return false;
        };
        let k = phone.screen.density / design_scale;
        scroll_by(&mut phone.scroll, dy / k, touch)
    }

    pub(super) fn paint_phone(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let Some(mut phone) = self.phone.take() else {
            return;
        };
        let lay = env.layout;
        ui::backdrop(
            p,
            lay.full,
            Hue::WashViolet,
            &[ui::Glow {
                rect: Rect::new(lay.w * 0.35, -lay.w * 0.45, lay.w, lay.w),
                hue: Hue::GlowViolet,
            }],
        );
        let model = phone.sync(self);
        let screen = phone.screen;
        let [left, top, right, bottom] = screen.safe;
        let (w, h) = (screen.width, screen.height);
        let k = screen.density / lay.scale;
        let inner = phone.inner_w();
        let lit = phone.keyed && ui::keyboard_lit(true);
        let focus = lit
            .then(|| {
                let f = phone.grid.focus();
                model.cell(f.row, f.col)
            })
            .flatten();
        let notes = messages(self, env);
        let (filter, all_resume) = (phone.filter, phone.all_resume);
        let reduced = env.settings.reduced;
        let at = Rect::new(left + PAD, 0.0, inner, TALL);
        if let Some(c) = focus {
            phone.pane.ui.set_focus(c.id());
        }
        phone.pane.layout_with(
            look(),
            at,
            reduced,
            &mut |t: &mut Tree, _: &Responses, _: &Query| {
                page(t, self, &model, &notes, filter, all_resume, inner, focus)
            },
        );

        let view_h = (h - top).max(1.0);
        let content = phone.pane.ui.responses.get(PAGE).rect.h + bottom;
        phone.scroll.set_reduced(reduced);
        phone.scroll.set_extent(content, view_h);
        if std::mem::take(&mut phone.reveal)
            && let Some(c) = focus
            && !matches!(c, Cell::Search)
        {
            let r = phone.pane.ui.responses.get(c.id()).rect;
            let off = phone.scroll.offset();
            let low = r.bottom() + CAPTION_H + PAD + bottom - view_h;
            if low > off {
                phone.scroll.scroll_to(low.min(r.y - PAD));
            } else if r.y - PAD < off {
                phone.scroll.scroll_to((r.y - PAD).max(0.0));
            }
        }
        let origin = (left + PAD, top - phone.scroll.offset());
        let window = Rect::new(0.0, top, w, view_h);
        let clip = Rect::new(0.0, window.y * k, w * k, window.h * k);

        self.hits.begin();
        phone.targets.clear();
        p.push_scale_about(0.0, 0.0, k);
        p.push_clip(window);
        let skin = card_skin();
        for (row, cells) in model.cells.iter().enumerate() {
            for (col, &cell) in cells.iter().enumerate() {
                if cell == Cell::Search {
                    continue;
                }
                let r = phone.pane.ui.responses.get(cell.id()).rect;
                if r.w <= 0.0 {
                    continue;
                }
                let r = Rect::new(r.x + origin.0, r.y + origin.1, r.w, r.h);
                phone.targets.push((cell, r));
                if r.bottom() < window.y || r.y > window.bottom() {
                    continue;
                }
                self.hits.item(
                    Rect::new(r.x * k, r.y * k, r.w * k, r.h * k),
                    Some(clip),
                    row,
                    col,
                );
                let shown = match cell {
                    Cell::Item(a, b) => item(&self.rows, (a, b)).map(|it| (it, true)),
                    Cell::Details => model
                        .resume
                        .and_then(|at| item(&self.rows, at))
                        .map(|it| (it, false)),
                    _ => None,
                };
                if let Some((it, poster)) = shown {
                    let mut look = ui::card_look(0.0);
                    look.radius = CARD_RADIUS;
                    look.title_below = false;
                    look.badges = false;
                    look.dim = if poster { 0.0 } else { 0.25 };
                    ui::card_in(st, p, &skin, it, r, &look, poster);
                    if !poster {
                        badges(st, p, it, r);
                    }
                }
            }
        }
        p.push_translate(origin.0, origin.1);
        phone.pane.ui.paint(p);
        p.pop_transform();
        if let Some(&(cell, r)) = phone.targets.iter().find(|(c, _)| focus == Some(*c)) {
            let radius = match cell {
                Cell::Item(..) | Cell::Details => CARD_RADIUS,
                _ => r.h * 0.5,
            };
            glass_bench_ui::focus_ring(p, &skin, r, radius, 1.0);
        }
        p.pop_clip();

        let fab = Rect::new(w - right - PAD - FAB, h - bottom - PAD - FAB, FAB, FAB);
        phone.fixed.layout_with(
            look(),
            fab,
            reduced,
            &mut |t: &mut Tree, _: &Responses, _: &Query| {
                button(t, Cell::Search, "", FAB, FAB, true, focus);
            },
        );
        phone.fixed.draw(p, fab);
        glass_bench_ui::icon_fit(p, fab.inflate(-18.0), search_icon(), ui::ink());
        if focus == Some(Cell::Search) {
            glass_bench_ui::focus_ring(p, &skin, fab, FAB * 0.5, 1.0);
        }
        p.pop_transform();
        if let Some(row) = model.cells.iter().position(|r| r[..] == [Cell::Search]) {
            self.hits.item(
                Rect::new(fab.x * k, fab.y * k, fab.w * k, fab.h * k),
                None,
                row,
                0,
            );
            phone.targets.push((Cell::Search, fab));
        }
        self.phone = Some(phone);
    }
}

fn badges(st: &mut Stage, p: &mut Painter, it: &MediaItem, card: Rect) {
    let mut x = card.x + PAD;
    for b in it.badges().shown(tv_core::badges::MAX_BADGES) {
        let w = ui::pill(st, p, x, card.y + 14.0, 22.0, &b.text, false);
        x += w + 6.0;
        if x > card.right() - PAD - w {
            break;
        }
    }
}

fn search_icon() -> Icon {
    Icon::named("search").unwrap_or_else(|| {
        Icon::custom(
            "search",
            "M10 2C14.42 2 18 5.58 18 10C18 14.42 14.42 18 10 18C5.58 18 2 14.42 2 10\
             C2 5.58 5.58 2 10 2Z\
             M10 4.6C7 4.6 4.6 7 4.6 10C4.6 13 7 15.4 10 15.4C13 15.4 15.4 13 15.4 10\
             C15.4 7 13 4.6 10 4.6Z\
             M14.6 16.4L16.4 14.6L22 20.2L20.2 22Z",
            24.0,
            24.0,
        )
        .unwrap_or(Icon::Info)
    })
}
