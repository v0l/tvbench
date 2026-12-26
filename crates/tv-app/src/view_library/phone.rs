use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::scroll::FocusVia;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Space, Tree};

use super::{LibraryView, Sort};
use crate::app::Env;
use crate::layout::PhoneScreen;
use crate::phone_page::{self, CARD_RADIUS, PAD, PhoneCell, PhonePage, TOUCH, badges, card_skin};
use crate::stage::Stage;
use crate::ui;
use crate::view_home::Outcome;

const GAP: f32 = 10.0;
const CELL_MIN_W: f32 = 160.0;
const POSTER_ASPECT: f32 = 1.5;
const TITLE_LINES: usize = 2;
const TITLE_SIZE: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Filter(usize),
    Sort(usize),
    Item(usize, usize),
}

impl PhoneCell for Cell {
    fn id(self) -> Id {
        match self {
            Cell::Filter(i) => Id::new("phone-library-filter").index(i as u32),
            Cell::Sort(i) => Id::new("phone-library-sort").index(i as u32),
            Cell::Item(r, c) => Id::new("phone-library-item")
                .index(r as u32)
                .index(c as u32),
        }
    }
}

pub(super) struct Phone {
    pub(super) page: PhonePage<Cell>,
    pub(super) cols: usize,
    solid: Vec<(usize, usize)>,
}

impl crate::phone_page::HasScreen for Phone {
    fn screen_mut(&mut self) -> &mut PhoneScreen {
        &mut self.page.screen
    }
}

impl Phone {
    fn new(screen: PhoneScreen) -> Phone {
        Phone {
            page: PhonePage::new(screen),
            cols: 2,
            solid: Vec::new(),
        }
    }
}

fn cols_for(width: f32) -> usize {
    (((width + GAP) / (CELL_MIN_W + GAP)).floor() as usize).clamp(2, 4)
}

impl LibraryView {
    pub(super) fn sync_phone(&mut self, env: &Env) {
        phone_page::switch(&mut self.phone, env, "library", Phone::new);
    }

    fn phone_cells(&mut self, phone: &mut Phone) {
        phone.cols = cols_for(phone.page.inner_w());
        let cols = phone.cols;
        let filters: Vec<Cell> = (0..self.lib.filters().len()).map(Cell::Filter).collect();
        let sorts: Vec<Cell> = (0..Sort::ALL.len()).map(Cell::Sort).collect();
        let rows: Vec<Vec<Cell>> = self
            .shown
            .chunks(cols)
            .enumerate()
            .map(|(r, line)| (0..line.len()).map(|c| Cell::Item(r, c)).collect())
            .collect();
        let mut cells = vec![filters, sorts];
        cells.extend(rows);
        phone.page.sync(cells, (2, 0));
    }

    pub(crate) fn phone_unlit(&self) -> bool {
        self.phone.as_ref().is_some_and(|p| !p.page.lit)
    }

    pub(crate) fn phone_solid(&self) -> &[(usize, usize)] {
        self.phone
            .as_ref()
            .map(|p| p.solid.as_slice())
            .unwrap_or(&[])
    }

    pub fn phone_targets(&self) -> &[(Cell, Rect)] {
        self.phone.as_ref().map(|p| p.page.targets()).unwrap_or(&[])
    }

    pub fn phone_cols(&self) -> Option<usize> {
        self.phone.as_ref().map(|p| p.cols)
    }

    pub fn phone_on(&self) -> bool {
        self.phone.is_some()
    }

    pub fn phone_screen_facts(&self) -> Option<PhoneScreen> {
        self.phone.as_ref().map(|p| p.page.screen)
    }

    pub(crate) fn phone_toggle_favourite(&mut self, env: &Env) -> Option<&'static str> {
        let cell = self.phone.as_ref().and_then(|p| p.page.focused())?;
        let Cell::Item(row, col) = cell else {
            return None;
        };
        let it = self.item_at(row + 1, col).cloned()?;
        let on = !it.favourite;
        env.data.set_favourite(&it.id, on);
        for (item, _) in &mut self.all {
            if item.id == it.id {
                item.favourite = on;
            }
        }
        Some(if on {
            "Added to favourites"
        } else {
            "Removed from favourites"
        })
    }

    pub(crate) fn phone_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        let Some(mut phone) = self.phone.take() else {
            return Outcome::None;
        };
        let cols = phone.cols;
        self.phone_cells(&mut phone);
        let cell = phone.page.press(key);
        let from = cell
            .and_then(|c| {
                phone
                    .page
                    .targets()
                    .iter()
                    .find(|(x, _)| *x == c)
                    .map(|(_, r)| {
                        let k = phone.page.screen.density / env.layout.scale;
                        Rect::new(r.x * k, r.y * k, r.w * k, r.h * k)
                    })
            })
            .unwrap_or_default();
        let out = match cell {
            Some(c) => self.phone_select(c, cols, from, env),
            None => Outcome::None,
        };
        self.phone = Some(phone);
        out
    }

    fn phone_select(&mut self, cell: Cell, cols: usize, from: Rect, _env: &Env) -> Outcome {
        match cell {
            Cell::Filter(i) => {
                self.choose_filter(i);
                start_top(self);
                Outcome::None
            }
            Cell::Sort(i) => {
                self.choose_sort(i);
                start_top(self);
                Outcome::None
            }
            Cell::Item(r, c) => match self
                .shown
                .get(r * cols.max(1) + c)
                .and_then(|i| self.all.get(*i))
                .map(|(it, _)| it.clone())
            {
                Some(it) => Outcome::OpenDetails {
                    item: Box::new(it),
                    from,
                    slot: (r + 1, c),
                },
                None => Outcome::None,
            },
        }
    }

    pub(crate) fn phone_focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> Option<bool> {
        let p = self.phone.as_mut()?;
        Some(p.page.focus_at(row, col, via))
    }

    pub(super) fn paint_phone(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let Some(mut phone) = self.phone.take() else {
            return;
        };
        let lay = env.layout;
        self.backdrop.paint(
            st,
            p,
            lay.full,
            ui::ambient_drift(st, self.t, env.settings.reduced),
        );
        glass_bench_ui::dimmed_backdrop(p, &ui::skin(), lay.full, 0.9, 0.62);

        self.phone_cells(&mut phone);
        let inner = phone.page.inner_w();
        let focus = phone.page.lit_cell();
        let filters: Vec<&str> = self.lib.filters().iter().map(|(_, l)| *l).collect();
        let sorts: Vec<&str> = Sort::ALL.iter().map(|s| s.label()).collect();
        let title = self.lib.title().to_string();
        let count = tv_core::count::counted(self.shown.len(), "title");
        let filter = self.filter_index();
        let sort = self.sort_choice();
        let cols = phone.cols;
        let titles: Vec<String> = self
            .shown
            .iter()
            .filter_map(|i| self.all.get(*i).map(|(it, _)| it.title.clone()))
            .collect();
        let loading = self.loading;
        let empty = self.shown.is_empty();
        let body = Body {
            w: inner,
            title: &title,
            count: &count,
            filters: &filters,
            sorts: &sorts,
            filter,
            sort,
            cols,
            titles: &titles,
            loading,
            empty,
            focus,
        };
        phone
            .page
            .layout(env, &mut |t: &mut Tree, _: &Responses, _: &Query| {
                body.build(t)
            });

        let skin = card_skin();
        let all = &self.all;
        let shown = &self.shown;
        phone.solid.clear();
        let solid = &mut phone.solid;
        let focus_cell = focus;
        phone.page.paint(
            p,
            &mut self.hits,
            &mut |p, cell, at, r| {
                if matches!(cell, Cell::Filter(_) | Cell::Sort(_)) {
                    solid.push(at);
                }
                let Cell::Item(row, col) = cell else {
                    return;
                };
                let n = row * cols + col;
                if let Some(idx) = shown.get(n)
                    && let Some((it, _)) = all.get(*idx)
                {
                    let mut look = ui::card_look(0.0);
                    look.radius = CARD_RADIUS;
                    look.title_below = false;
                    look.badges = false;
                    look.dim = 0.0;
                    ui::card_in(st, p, &skin, it, r, &look, false);
                    badges(st, p, it, r);
                }
            },
            &mut |p, targets| {
                for (cell, r) in targets {
                    if Some(*cell) == focus_cell && matches!(cell, Cell::Item(..)) {
                        glass_bench_ui::focus_ring(p, &skin, *r, CARD_RADIUS, 1.0);
                    }
                }
            },
        );
        self.phone = Some(phone);
    }
}

fn start_top(view: &mut LibraryView) {
    if let Some(p) = &mut view.phone {
        p.page.to_top();
    }
}

struct Body<'a> {
    w: f32,
    title: &'a str,
    count: &'a str,
    filters: &'a [&'a str],
    sorts: &'a [&'a str],
    filter: usize,
    sort: usize,
    cols: usize,
    titles: &'a [String],
    loading: bool,
    empty: bool,
    focus: Option<Cell>,
}

impl Body<'_> {
    fn build(&self, t: &mut Tree) {
        let w = self.w;
        phone_page::root(t, w);
        phone_page::space(t, 8.0);
        t.row().w(w).h(TOUCH).gap(Space::None).align(Align::Center);
        phone_page::label(t, self.title, 28.0, w * 0.62);
        phone_page::soft(t, self.count, 13.0, w * 0.38);
        t.end();
        phone_page::space(t, 8.0);
        self.row(t, false);
        phone_page::space(t, 8.0);
        self.row(t, true);
        phone_page::space(t, 14.0);
        if self.loading {
            phone_page::soft(t, "Loading", 13.0, w);
        } else if self.empty {
            phone_page::label(t, "Nothing here yet.", 17.0, w);
            phone_page::soft(
                t,
                "Add a source in Settings or pick another filter.",
                13.0,
                w,
            );
        } else {
            self.posters(t);
        }
        phone_page::space(t, PAD * 2.0);
        t.end();
    }

    fn row(&self, t: &mut Tree, sorts: bool) {
        let (labels, on, cell) = if sorts {
            (self.sorts, self.sort, Cell::Sort as fn(usize) -> Cell)
        } else {
            (self.filters, self.filter, Cell::Filter as fn(usize) -> Cell)
        };
        let w = self.w;
        t.row().w(w).gap(Space::None).align(Align::Start);
        for (i, label) in labels.iter().enumerate() {
            if i > 0 {
                t.spacer().w(8.0).flex(0.0);
            }
            let cw = (w - 8.0 * (labels.len() as f32 - 1.0)) / labels.len() as f32;
            let c = cell(i);
            phone_page::button(t, c, label, cw, TOUCH, i == on, self.focus == Some(c));
        }
        t.end();
    }

    fn posters(&self, t: &mut Tree) {
        let w = self.w;
        let cols = self.cols.max(1);
        let cw = (w - GAP * (cols as f32 - 1.0)) / cols as f32;
        for (r, line) in self.titles.chunks(cols).enumerate() {
            t.row().w(w).gap(Space::None).align(Align::Start);
            for (n, title) in line.iter().enumerate() {
                if n > 0 {
                    t.spacer().w(GAP).flex(0.0);
                }
                t.col().w(cw).gap(Space::None).flex(0.0);
                phone_page::art(t, Cell::Item(r, n), cw, cw * POSTER_ASPECT);
                phone_page::space(t, 6.0);
                phone_page::para(t, title, TITLE_SIZE, cw, false).wrap_lines(TITLE_LINES);
                t.end();
            }
            t.end();
            phone_page::space(t, GAP);
        }
    }
}
