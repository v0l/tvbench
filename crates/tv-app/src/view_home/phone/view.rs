use glass_bench_core::focus::{Action, Key};
use glass_bench_core::geom::Rect;
use glass_bench_core::scroll::FocusVia;
use glass_bench_render::Painter;
use glass_bench_ui::Icon;
use glass_bench_widgets::{Query, Responses, Tree};
use tv_core::media::MediaItem;

use super::model::item;
use super::page::{button, messages, page as build_page};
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

    pub(in crate::view_home) fn phone_focus_at(
        &mut self,
        row: usize,
        col: usize,
        via: FocusVia,
    ) -> bool {
        let Some(phone) = &mut self.phone else {
            return false;
        };
        let moved = phone.grid.focus_at(row, col);
        if moved && via == FocusVia::Key {
            phone.reveal = true;
        }
        moved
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
                build_page(t, self, &model, &notes, filter, all_resume, inner, focus)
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
