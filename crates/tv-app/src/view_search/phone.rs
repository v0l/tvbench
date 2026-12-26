use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::scroll::FocusVia;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Space, Tree};

use super::SearchView;
use crate::app::Env;
use crate::layout::PhoneScreen;
use crate::phone_page::{
    self, CARD_RADIUS, PAD, PhoneCell, PhonePage, TOUCH, art, badges, card_skin, label, para, soft,
    space,
};
use crate::stage::Stage;
use crate::text_widget::{self, FieldLook};
use crate::ui;
use crate::view_home::Outcome;

const FIELD_H: f32 = 56.0;
const FIELD_TEXT: f32 = 18.0;
const COL_GAP: f32 = 10.0;
const CELL_MIN_W: f32 = 130.0;
const POSTER_ASPECT: f32 = 1.5;
const TITLE_SIZE: f32 = 14.0;
const TITLE_LINES: usize = 2;
const CELL_GAP: f32 = 14.0;
const HEAD: f32 = TOUCH;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Field,
    Item(usize),
}

impl PhoneCell for Cell {
    fn id(self) -> Id {
        match self {
            Cell::Field => Id::new("phone-search-field"),
            Cell::Item(i) => Id::new("phone-search-item").index(i as u32),
        }
    }
}

pub(super) struct Phone {
    pub(super) page: PhonePage<Cell>,
    pub(super) cols: usize,
}

impl Phone {
    fn new(screen: PhoneScreen) -> Phone {
        let mut page = PhonePage::new(screen);
        page.head = HEAD;
        Phone { page, cols: 2 }
    }
}

fn cols_for(width: f32) -> usize {
    (((width + COL_GAP) / (CELL_MIN_W + COL_GAP)).floor() as usize).clamp(2, 3)
}

impl SearchView {
    pub(super) fn sync_phone(&mut self, env: &Env) {
        match (
            crate::layout::phone_of(&env.layout, &env.screen),
            &mut self.phone,
        ) {
            (Some(screen), Some(p)) => p.page.screen = screen,
            (Some(screen), None) => {
                log::info!("search layout phone {screen:?}");
                self.phone = Some(Box::new(Phone::new(screen)));
            }
            (None, Some(_)) => {
                log::info!("search layout tv");
                self.phone = None;
            }
            (None, None) => {}
        }
    }

    fn phone_cells(&mut self, phone: &mut Phone) -> Vec<Vec<Cell>> {
        phone.cols = cols_for(phone.page.inner_w());
        let cols = phone.cols;
        let n = self.results.len();
        let mut cells = vec![vec![Cell::Field]];
        cells.extend((0..n.div_ceil(cols)).map(|r| {
            (0..cols)
                .map(|c| Cell::Item(r * cols + c))
                .filter(|c| matches!(c, Cell::Item(i) if *i < n))
                .collect::<Vec<_>>()
        }));
        phone.page.sync(cells.clone(), (0, 0));
        cells
    }

    pub fn phone_on(&self) -> bool {
        self.phone.is_some()
    }

    pub(crate) fn phone_unlit(&self) -> bool {
        self.phone.as_ref().is_some_and(|p| !p.page.lit)
    }

    pub fn phone_focus(&self) -> Option<glass_bench_core::focus::Focus> {
        self.phone.as_ref().map(|p| p.page.grid.focus())
    }

    pub fn phone_targets(&self) -> &[(Cell, Rect)] {
        self.phone.as_ref().map(|p| p.page.targets()).unwrap_or(&[])
    }

    pub fn phone_placed(&self, cell: Cell) -> Option<Rect> {
        self.phone.as_ref()?.page.placed(cell.id())
    }

    pub fn phone_field(&self) -> Option<Rect> {
        self.phone_placed(Cell::Field)
    }

    pub fn phone_card(&self, index: usize) -> Option<Rect> {
        self.phone_placed(Cell::Item(index))
    }

    pub fn phone_screen_facts(&self) -> Option<PhoneScreen> {
        self.phone.as_ref().map(|p| p.page.screen)
    }

    pub(crate) fn phone_focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> Option<bool> {
        let p = self.phone.as_mut()?;
        Some(p.page.focus_at(row, col, via))
    }

    pub(crate) fn phone_scroll(&mut self, dy: f32, touch: bool, design_scale: f32) -> Option<bool> {
        let p = self.phone.as_mut()?;
        Some(p.page.scroll_by(dy, touch, design_scale))
    }

    pub(crate) fn phone_key(&mut self, key: Key, env: &mut Env) -> Option<Outcome> {
        let mut phone = self.phone.take()?;
        self.phone_cells(&mut phone);
        let cell = phone.page.press(key);
        let out = match cell {
            Some(cell) => self.phone_select(&mut phone, cell, env),
            None => Outcome::None,
        };
        self.phone = Some(phone);
        Some(out)
    }

    fn phone_select(&mut self, phone: &mut Phone, cell: Cell, env: &Env) -> Outcome {
        let from = phone.page.design_rect(cell, env.layout.scale);
        match cell {
            Cell::Field => {
                self.kb_reopen();
                Outcome::None
            }
            Cell::Item(i) => match self.results.get(i) {
                Some((it, _)) => Outcome::OpenDetails {
                    item: Box::new(it.clone()),
                    from,
                    slot: (i / phone.cols.max(1), i % phone.cols.max(1)),
                },
                None => Outcome::None,
            },
        }
    }

    pub(super) fn paint_phone(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let Some(mut phone) = self.phone.take() else {
            return;
        };
        let lay = env.layout;
        ui::backdrop(
            p,
            lay.full,
            crate::theme::Hue::WashViolet,
            &[ui::Glow {
                rect: Rect::new(lay.w * 0.5 - 300.0, -200.0, 1400.0, 1000.0),
                hue: crate::theme::Hue::GlowViolet,
            }],
        );
        let cells = self.phone_cells(&mut phone);
        let cols = phone.cols;
        let inner = phone.page.inner_w();
        let focus = phone.page.lit_cell();
        let query = self.query.text().to_string();
        let pending = self.pending.is_some();
        let suggestion = self.suggestion.clone();
        let titles: Vec<String> = self
            .results
            .iter()
            .map(|(it, _)| it.title.clone())
            .collect();
        let count = if query.trim().is_empty() {
            String::new()
        } else {
            tv_core::count::counted(titles.len(), "result")
        };
        let spans = &self.spans;
        let time = self.t;
        let reduced = env.settings.reduced;
        let body = Body {
            w: inner,
            query: &query,
            title: &count,
            titles: &titles,
            spans,
            cols,
            pending,
            suggestion: suggestion.as_deref(),
        };
        phone
            .page
            .layout(env, &mut |t: &mut Tree, _: &Responses, _: &Query| {
                body.build(t)
            });

        let skin = card_skin();
        let all = &self.results;
        let focus_cell = focus;
        let mut field_geom = None;
        phone.page.paint(
            p,
            &mut self.hits,
            &mut |p, cell, _at, r| {
                if cell == Cell::Field {
                    ui::glass(p, r, r.h * 0.5, 0.24);
                    field_geom = Some(text_widget::paint(
                        st,
                        p,
                        r,
                        &self.query,
                        &FieldLook {
                            size: FIELD_TEXT,
                            pad: 18.0,
                            focused: true,
                            time,
                            reduced,
                            placeholder: "Search titles and genres",
                        },
                    ));
                    return;
                }
                let Cell::Item(i) = cell else {
                    return;
                };
                if let Some((it, _)) = all.get(i) {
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
                    if Some(*cell) != focus_cell {
                        continue;
                    }
                    match cell {
                        Cell::Item(_) => {
                            glass_bench_ui::focus_ring(p, &skin, *r, CARD_RADIUS, 1.0);
                        }
                        Cell::Field => {
                            glass_bench_ui::focus_ring(p, &skin, *r, r.h * 0.5, 1.0);
                        }
                    }
                }
            },
        );
        let k = phone.page.screen.density / env.layout.scale;
        if let Some(g) = field_geom {
            self.hits.set_field(text_widget::scaled(g, k));
        }
        let _ = cells;
        self.phone = Some(phone);
    }
}

struct Body<'a> {
    w: f32,
    query: &'a str,
    title: &'a str,
    titles: &'a [String],
    spans: &'a [Vec<std::ops::Range<usize>>],
    cols: usize,
    pending: bool,
    suggestion: Option<&'a str>,
}

impl Body<'_> {
    fn build(&self, t: &mut Tree) {
        let w = self.w;
        let _ = self.spans;
        phone_page::root(t, w);
        space(t, 8.0);
        t.row().w(w).h(TOUCH).gap(Space::None).align(Align::Center);
        label(t, "Search", 28.0, w * 0.62);
        soft(t, self.title, 13.0, w * 0.38);
        t.end();
        space(t, 8.0);
        art(t, Cell::Field, w, FIELD_H);
        space(t, 14.0);
        if self.query.trim().is_empty() {
            label(t, "Search all your sources", 17.0, w);
            soft(t, "Type a title or genre.", 13.0, w);
        } else if self.titles.is_empty() && self.pending {
            soft(t, "Searching", 13.0, w);
        } else if self.titles.is_empty() {
            let hint = self
                .suggestion
                .map(|s| format!("Did you mean {s}?"))
                .unwrap_or_else(|| "Try fewer letters or a genre.".to_string());
            label(t, &format!("No match for {}", self.query), 17.0, w);
            soft(t, &hint, 13.0, w);
        } else {
            self.posters(t);
        }
        space(t, PAD * 2.0);
        t.end();
    }

    fn posters(&self, t: &mut Tree) {
        let w = self.w;
        let cols = self.cols.max(1);
        let cw = ((w - COL_GAP * (cols as f32 - 1.0)) / cols as f32).floor();
        for (r, line) in self.titles.chunks(cols).enumerate() {
            t.row().w(w).gap(Space::None).align(Align::Start);
            for (c, title) in line.iter().enumerate() {
                if c > 0 {
                    t.spacer().w(COL_GAP).flex(0.0);
                }
                t.col().w(cw).gap(Space::None).flex(0.0);
                art(t, Cell::Item(r * cols + c), cw, cw * POSTER_ASPECT);
                space(t, 6.0);
                para(t, title, TITLE_SIZE, cw, false).wrap_lines(TITLE_LINES);
                t.end();
            }
            t.end();
            space(t, CELL_GAP);
        }
    }
}
