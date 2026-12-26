use glass_bench_core::focus::{Action, Key};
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
use crate::page::scroll_by;
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui;
use crate::view_home::{HomeView, Outcome};

impl HomeView {
    pub(in crate::view_home) fn sync_phone(&mut self, env: &Env) {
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

    pub(crate) fn phone_unlit(&self) -> bool {
        self.phone.as_ref().is_some_and(|p| !p.lit)
    }

    pub(crate) fn phone_solid(&self) -> &[(usize, usize)] {
        self.phone
            .as_ref()
            .map(|p| p.solid.as_slice())
            .unwrap_or(&[])
    }

    pub fn phone_targets(&self) -> &[(Cell, Rect)] {
        self.phone
            .as_ref()
            .map(|p| p.targets.as_slice())
            .unwrap_or(&[])
    }

    pub(in crate::view_home) fn phone_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        let Some(mut phone) = self.phone.take() else {
            return Outcome::None;
        };
        let model = phone.sync(self);
        phone.lit = true;
        let out = match phone.grid.press(key) {
            Action::Moved => {
                let f = phone.grid.focus();
                if let Some(cell) = model.cell(f.row, f.col) {
                    phone.follow(cell);
                }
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

    pub(in crate::view_home) fn phone_focus_at(
        &mut self,
        row: usize,
        col: usize,
        via: FocusVia,
    ) -> bool {
        let Some(mut phone) = self.phone.take() else {
            return false;
        };
        let moved = phone.grid.focus_at(row, col);
        if via != FocusVia::Tap {
            phone.lit = true;
        }
        if moved && via == FocusVia::Key {
            let model = phone.sync(self);
            if let Some(cell) = model.cell(row, col) {
                phone.follow(cell);
            }
        }
        self.phone = Some(phone);
        moved
    }

    pub(in crate::view_home) fn phone_show_focus(&mut self, on: bool) {
        if let Some(phone) = &mut self.phone {
            phone.lit &= on;
        }
    }

    pub(in crate::view_home) fn phone_scroll(
        &mut self,
        dy: f32,
        touch: bool,
        design_scale: f32,
    ) -> bool {
        let Some(phone) = &mut self.phone else {
            return false;
        };
        let k = phone.screen.density / design_scale;
        scroll_by(&mut phone.scroll, dy / k, touch)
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
        let screen = phone.screen;
        let [left, top, _, bottom] = screen.safe;
        let (w, h) = (screen.width, screen.height);
        let k = screen.density / lay.scale;
        let inner = phone.inner_w();
        let lit = phone.lit;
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
        phone.pane.layout_with(
            look(),
            at,
            reduced,
            &mut |t: &mut Tree, _: &Responses, _: &Query| {
                build_page(t, self, &model, &notes, filter, all_resume, inner, focus)
            },
        );

        let view_h = (h - top).max(1.0);
        let content = phone.pane.ui.responses.get(PAGE).rect.h + bottom;
        let spec = tv_core::scroll::ScrollSpec::new(content, view_h, ui::scroll_anchor())
            .end_at_anchor()
            .scroll_when_short();
        phone.scroll.set_reduced(reduced);
        phone
            .scroll
            .set_extent(if lit { spec.extent() } else { content }, view_h);
        phone.reveal = Some(spec);
        let origin = (left + PAD, top - phone.scroll.offset());
        let window = Rect::new(0.0, top, w, view_h);
        let clip = Rect::new(0.0, window.y * k, w * k, window.h * k);

        self.hits.begin();
        phone.targets.clear();
        phone.solid.clear();
        p.push_scale_about(0.0, 0.0, k);
        p.push_clip(window);
        let skin = card_skin();
        for (row, cells) in model.cells.iter().enumerate() {
            for (col, &cell) in cells.iter().enumerate() {
                let r = phone.pane.ui.responses.get(cell.id()).rect;
                if r.w <= 0.0 {
                    continue;
                }
                let r = Rect::new(r.x + origin.0, r.y + origin.1, r.w, r.h);
                phone.targets.push((cell, r));
                if cell == Cell::Resume || cell == Cell::Filter(filter) {
                    phone.solid.push((row, col));
                }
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
        if let Some(&(cell, r)) = phone.targets.iter().find(|(c, _)| focus == Some(*c))
            && matches!(cell, Cell::Details | Cell::Item(..))
        {
            glass_bench_ui::focus_ring(p, &skin, r, CARD_RADIUS, 1.0);
        }
        if let Some(&(_, r)) = phone.targets.iter().find(|(c, _)| *c == Cell::Search) {
            let ink = if focus == Some(Cell::Search) {
                ui::ink()
            } else {
                ui::paper(0.92)
            };
            glass_bench_ui::icon_fit(p, r.inflate(-14.0), search_icon(), ink);
        }
        p.pop_clip();
        p.pop_transform();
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
