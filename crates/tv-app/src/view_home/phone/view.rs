use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::scroll::FocusVia;
use glass_bench_render::Painter;
use glass_bench_ui::Icon;
use glass_bench_widgets::{Query, Responses, Tree};
use tv_core::media::MediaItem;

use super::model::item;
use super::page::{messages, page as build_page};
use super::*;
use crate::app::Env;
use crate::nav::Destination;
use crate::phone_page::{self, CARD_RADIUS, PAD, card_skin};
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui;
use crate::view_home::{HomeView, Outcome};

impl HomeView {
    pub(in crate::view_home) fn sync_phone(&mut self, env: &Env) {
        match (phone_page::screen(env), &mut self.phone) {
            (Some(screen), Some(p)) => p.page.screen = screen,
            (Some(screen), None) => {
                log::info!("home layout phone {screen:?}");
                self.phone = Some(Box::new(Phone::new(screen)));
            }
            (None, Some(_)) => {
                let lay = env.layout;
                log::info!("home layout tv {}x{}", lay.w * lay.scale, lay.h * lay.scale);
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

    pub(in crate::view_home) fn phone_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        let Some(mut phone) = self.phone.take() else {
            return Outcome::None;
        };
        let model = phone.sync(self);
        let out = match phone.page.press(key, &model.cells) {
            Some(cell) => self.phone_select(&mut phone, cell, env),
            None => Outcome::None,
        };
        self.phone = Some(phone);
        out
    }

    fn phone_select(&mut self, phone: &mut Phone, cell: Cell, env: &Env) -> Outcome {
        let from = phone.page.design_rect(cell, env.layout.scale);
        let model = phone.sync(self);
        let f = phone.page.grid.focus();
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

    pub(in crate::view_home) fn phone_focus_at(
        &mut self,
        row: usize,
        col: usize,
        via: FocusVia,
    ) -> bool {
        let Some(mut phone) = self.phone.take() else {
            return false;
        };
        let model = phone.sync(self);
        let moved = phone.page.focus_at(row, col, via, &model.cells);
        self.phone = Some(phone);
        moved
    }

    pub(in crate::view_home) fn phone_show_focus(&mut self, on: bool) {
        if let Some(phone) = &mut self.phone {
            phone.page.lit &= on;
        }
    }

    pub(in crate::view_home) fn phone_scroll(
        &mut self,
        dy: f32,
        touch: bool,
        design_scale: f32,
    ) -> bool {
        self.phone
            .as_mut()
            .is_some_and(|p| p.page.scroll_by(dy, touch, design_scale))
    }

    pub(in crate::view_home) fn paint_phone(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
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
        let inner = phone.page.inner_w();
        let focus = phone
            .page
            .lit
            .then(|| phone.page.focused(&model.cells))
            .flatten();
        let notes = messages(self, env);
        let (filter, all_resume) = (phone.filter, phone.all_resume);
        let frame = phone
            .page
            .layout(env, &mut |t: &mut Tree, _: &Responses, _: &Query| {
                build_page(t, self, &model, &notes, filter, all_resume, inner, focus)
            });

        let skin = card_skin();
        phone.solid.clear();
        let solid = &mut phone.solid;
        let rows = &self.rows;
        phone.page.paint(
            p,
            frame,
            &mut self.hits,
            &model.cells,
            &mut |p, cell, at, r| {
                if cell == Cell::Resume || cell == Cell::Filter(filter) {
                    solid.push(at);
                }
                let shown = match cell {
                    Cell::Item(a, b) => item(rows, (a, b)).map(|it| (it, true)),
                    Cell::Details => model
                        .resume
                        .and_then(|at| item(rows, at))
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
            },
            &mut |p, targets| {
                if let Some(&(cell, r)) = targets.iter().find(|(c, _)| focus == Some(*c))
                    && matches!(cell, Cell::Details | Cell::Item(..))
                {
                    glass_bench_ui::focus_ring(p, &skin, r, CARD_RADIUS, 1.0);
                }
                if let Some(&(_, r)) = targets.iter().find(|(c, _)| *c == Cell::Search) {
                    let ink = if focus == Some(Cell::Search) {
                        ui::ink()
                    } else {
                        ui::paper(0.92)
                    };
                    glass_bench_ui::icon_fit(p, r.inflate(-14.0), search_icon(), ink);
                }
            },
        );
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
