use glass_bench_core::scroll::FocusVia;
use glass_bench_widgets::{Align, Id, Query, Responses, Space, Tree};

use super::*;
use crate::layout::PhoneScreen;
use crate::phone_page::{
    self, CARD_RADIUS, PAD, PhoneCell, PhonePage, TOUCH, art, badges, button, card_skin, label,
    para, soft, space,
};

pub const HERO: Id = Id::new("phone-details-hero");
pub const TITLE: Id = Id::new("phone-details-title");
pub const PLOT: Id = Id::new("phone-details-plot");

const HERO_ASPECT: f32 = 9.0 / 16.0;
const HERO_SHARE: f32 = 0.55;
const THUMB_W: f32 = 96.0;
const THUMB_H: f32 = 54.0;
const CHILD_H: f32 = 76.0;
const GAP: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Action(usize),
    Transcode,
    Child(usize),
}

impl PhoneCell for Cell {
    fn id(self) -> Id {
        match self {
            Cell::Action(i) => Id::new("phone-details-action").index(i as u32),
            Cell::Transcode => Id::new("phone-details-transcode"),
            Cell::Child(i) => Id::new("phone-details-child").index(i as u32),
        }
    }
}

struct Body<'a> {
    view: &'a DetailsView,
    note: Option<String>,
    hero_h: f32,
    w: f32,
    focus: Option<Cell>,
}

impl Body<'_> {
    fn build(&self, t: &mut Tree) {
        let (v, w) = (self.view, self.w);
        let item = &v.item;
        phone_page::root(t, w);
        space(t, 8.0);
        art(t, HeroCell, w, self.hero_h);
        space(t, 14.0);
        para(t, &item.title, 24.0, w, false).id(TITLE);
        space(t, 6.0);
        let mut meta = vec![item.kind.label().to_string()];
        meta.extend([item.meta_line()].into_iter().filter(|s| !s.is_empty()));
        meta.extend(item.next_up.clone());
        meta.extend(item.metadata_from.as_ref().map(|s| format!("from {s}")));
        para(t, &meta.join("   "), 13.0, w, true);
        if let Some(plot) = &item.overview {
            space(t, GAP + 2.0);
            para(t, plot, 15.0, w, true).id(PLOT);
        }
        for text in self.note.iter().chain(v.warn.as_ref().map(|w| &w.sentence)) {
            space(t, GAP);
            para(t, text, 13.0, w, false);
        }
        if let Some(n) = v.warn.as_ref().and_then(|w| w.note.as_ref()) {
            para(t, n, 13.0, w, true);
        }
        if let Some(err) = &v.error {
            space(t, GAP);
            para(t, "Details could not load.", 17.0, w, false);
            para(t, err, 13.0, w, true);
        }
        if v.loading {
            space(t, GAP);
            soft(t, "Loading", 13.0, w);
        }
        space(t, 14.0);
        for (i, (text, _)) in v.buttons.iter().enumerate() {
            let cell = Cell::Action(i);
            button(t, cell, text, w, TOUCH, i == 0, self.focus == Some(cell));
            space(t, GAP);
        }
        if let Some(target) = v.warn.as_ref().and_then(Warn::target_label) {
            let cell = Cell::Transcode;
            let text = format!("Play transcoded: {target}");
            button(t, cell, &text, w, TOUCH, false, self.focus == Some(cell));
            space(t, GAP);
        }
        if item.kind == MediaKind::Channel
            && let Some((now, next)) = ui::now_line(&v.guide, now_secs())
        {
            para(t, &now, 15.0, w, false);
            if let Some(next) = next {
                para(t, &next, 13.0, w, true);
            }
            space(t, GAP);
        }
        if !item.cast.is_empty() {
            space(t, 4.0);
            label(t, "Cast", 17.0, w);
            para(t, &item.cast.join(", "), 13.0, w, true);
            space(t, GAP);
        }
        self.children(t);
        space(t, PAD * 2.0);
        t.end();
    }

    fn children(&self, t: &mut Tree) {
        let (v, w) = (self.view, self.w);
        if v.children().is_empty() {
            return;
        }
        space(t, 8.0);
        label(t, v.children_title(), 19.0, w);
        space(t, 6.0);
        let text_w = w - THUMB_W - GAP;
        for (i, c) in v.children().iter().enumerate() {
            t.stack().w(w).h(CHILD_H).flex(0.0);
            art(t, Cell::Child(i), w, CHILD_H);
            t.row()
                .w(w)
                .h(CHILD_H)
                .gap(Space::None)
                .align(Align::Center);
            t.spacer().w(THUMB_W + GAP).flex(0.0);
            t.col().w(text_w).gap(Space::None).flex(0.0);
            t.label(&c.title)
                .role(glass_bench_widgets::Role::Title)
                .text_size(14.0)
                .w(text_w)
                .wrap_lines(2);
            let meta = c.meta_line();
            if !meta.is_empty() {
                soft(t, &meta, 12.0, text_w);
            }
            t.end();
            t.end();
            t.end();
            space(t, 4.0);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct HeroCell;

impl PhoneCell for HeroCell {
    fn id(self) -> Id {
        HERO
    }
}

impl DetailsView {
    pub(super) fn sync_phone(&mut self, env: &Env) {
        match (phone_page::screen(env), &mut self.phone) {
            (Some(screen), Some(p)) => p.screen = screen,
            (Some(screen), None) => {
                log::info!("details layout phone {screen:?}");
                let mut page = PhonePage::new(screen);
                page.head = TOUCH;
                self.phone = Some(Box::new(page));
            }
            (None, Some(_)) => {
                log::info!("details layout tv");
                self.phone = None;
            }
            (None, None) => {}
        }
        let cells = self.phone_cells();
        if let Some(p) = &mut self.phone {
            p.sync(cells, (0, 0));
        }
    }

    fn phone_cells(&self) -> Vec<Vec<Cell>> {
        let mut cells: Vec<Vec<Cell>> = (0..self.buttons.len())
            .map(|i| vec![Cell::Action(i)])
            .collect();
        if self.warn.as_ref().is_some_and(|w| w.target.is_some()) {
            cells.push(vec![Cell::Transcode]);
        }
        cells.extend((0..self.children().len()).map(|i| vec![Cell::Child(i)]));
        cells
    }

    pub fn phone_targets(&self) -> &[(Cell, Rect)] {
        self.phone.as_ref().map(|p| p.targets()).unwrap_or(&[])
    }

    pub fn phone_placed(&self, id: Id) -> Option<Rect> {
        self.phone.as_ref()?.placed(id)
    }

    pub(crate) fn phone_screen(&self) -> Option<PhoneScreen> {
        self.phone.as_ref().map(|p| p.screen)
    }

    pub(crate) fn phone_unlit(&self) -> bool {
        self.phone.as_ref().is_some_and(|p| !p.lit)
    }

    pub fn focus(&self) -> glass_bench_core::focus::Focus {
        match &self.phone {
            Some(p) => p.grid.focus(),
            None => self.grid.focus(),
        }
    }

    pub(super) fn phone_key(&mut self, key: Key, env: &mut Env) -> Outcome {
        let Some(cell) = self.phone.as_mut().and_then(|p| p.press(key)) else {
            return Outcome::None;
        };
        match cell {
            Cell::Action(i) => self.act(i, env),
            Cell::Transcode => self.play_transcoded(),
            Cell::Child(i) => {
                let Some(p) = &self.phone else {
                    return Outcome::None;
                };
                let from = p.design_rect(cell, env.layout.scale);
                let f = p.grid.focus();
                self.open_child(i, from, (f.row, f.col))
            }
        }
    }

    pub(super) fn phone_focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> bool {
        self.phone
            .as_mut()
            .is_some_and(|p| p.focus_at(row, col, via))
    }

    pub(super) fn paint_phone(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let Some(mut phone) = self.phone.take() else {
            return;
        };
        self.paint_backdrop(st, p, env);
        let w = phone.inner_w();
        let note = self
            .audio_note
            .text(&env.audio, &self.item.media)
            .map(str::to_string);
        let body = Body {
            view: self,
            note,
            hero_h: (w * HERO_ASPECT).min(phone.screen.height * HERO_SHARE),
            w,
            focus: phone.lit_cell(),
        };
        phone.layout(env, &mut |t: &mut Tree, _: &Responses, _: &Query| {
            body.build(t)
        });
        let focus = body.focus;

        let skin = card_skin();
        let mut look = ui::card_look(0.0);
        look.radius = CARD_RADIUS;
        look.title_below = false;
        look.badges = false;
        look.dim = 0.0;
        p.push_alpha(self.enter.value());
        if let Some(r) = phone.placed(HERO) {
            phone.clipped(p, &mut |p| {
                ui::card_in(st, p, &skin, &self.item, r, &look, false);
                badges(st, p, &self.item, r);
            });
        }
        let kids = self
            .details
            .as_ref()
            .map(|d| d.children.as_slice())
            .unwrap_or(&[]);
        phone.paint(
            p,
            &mut self.hits,
            &mut |p, cell, _, r| {
                if let Cell::Child(i) = cell
                    && let Some(c) = kids.get(i)
                {
                    let thumb = Rect::new(r.x, r.y + (r.h - THUMB_H) * 0.5, THUMB_W, THUMB_H);
                    ui::card_in(st, p, &skin, c, thumb, &look, false);
                }
            },
            &mut |p, targets| {
                if let Some(&(_, r)) = targets
                    .iter()
                    .find(|(c, _)| matches!(c, Cell::Child(_)) && focus == Some(*c))
                {
                    glass_bench_ui::focus_ring(p, &skin, r, CARD_RADIUS, 1.0);
                }
            },
        );
        p.pop_alpha();
        self.phone = Some(phone);
    }
}
