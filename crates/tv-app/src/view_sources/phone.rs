use std::mem::{Discriminant, discriminant};

use glass_bench_core::geom::Rect;
use glass_bench_core::keyboard::{Cell as KeyCell, Keyboard};
use glass_bench_core::scroll::FocusVia;
use glass_bench_widgets::{Align, Id, Query, Responses, Space, Tree};
use tv_core::sources::editor::PickItem;

use super::*;
use crate::layout::PhoneScreen;
use crate::page_head::rgb;
use crate::phone_page::{
    self, CARD_RADIUS, PhoneCell, PhonePage, TOUCH, button, card_skin, para, space,
};
use crate::text_widget::{self, FieldLook};

const ROW_MIN_H: f32 = 64.0;
const ROW_PAD: f32 = 12.0;
const BADGE: f32 = 40.0;
const FIELD_H: f32 = 56.0;
const FIELD: Id = Id::new("phone-source-field");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Row(usize),
    Reveal,
    Done,
}

impl PhoneCell for Cell {
    fn id(self) -> Id {
        match self {
            Cell::Row(i) => Id::new("phone-source-row").index(i as u32),
            Cell::Reveal => Id::new("phone-source-reveal"),
            Cell::Done => Id::new("phone-source-done"),
        }
    }
}

struct Entry {
    title: String,
    value: String,
    detail: String,
    error: bool,
    pick: Option<PickItem>,
}

enum Part {
    Title(String),
    Heading(String),
    Note(String, bool),
    Code(String),
    Busy,
    Field,
    Button(Cell, String, bool),
    Row(usize, Entry),
}

impl Part {
    fn cell(&self) -> Option<Cell> {
        match self {
            Part::Button(cell, ..) => Some(*cell),
            Part::Row(i, _) => Some(Cell::Row(*i)),
            _ => None,
        }
    }
}

fn depth(stage: &Stage) -> u8 {
    match stage {
        Stage::Pick { .. } => 0,
        Stage::Form { .. } => 1,
        Stage::Keyboard { .. }
        | Stage::Folder { .. }
        | Stage::Working { .. }
        | Stage::QuickConnect { .. } => 2,
        Stage::Done => 3,
    }
}

pub(super) struct Phone {
    page: PhonePage<Cell>,
    stage: Option<(Discriminant<Stage>, u8)>,
    left_at: Vec<(Discriminant<Stage>, f32)>,
    followed: Option<(Discriminant<Stage>, usize)>,
    design_scale: f32,
}

impl phone_page::HasScreen for Phone {
    fn screen_mut(&mut self) -> &mut PhoneScreen {
        &mut self.page.screen
    }
}

impl Phone {
    fn new(screen: PhoneScreen) -> Phone {
        let mut page = PhonePage::new(screen);
        page.head = TOUCH;
        Phone {
            page,
            stage: None,
            left_at: Vec::new(),
            followed: None,
            design_scale: 1.0,
        }
    }
}

impl Phone {
    fn enter(&mut self, stage: &Stage) {
        let now = (discriminant(stage), depth(stage));
        let before = self.stage.replace(now);
        if before.is_some_and(|b| b == now) {
            return;
        }
        if let Some((kind, _)) = before {
            self.left_at.retain(|(k, _)| *k != kind);
            self.left_at.push((kind, self.page.offset()));
        }
        let back = before.is_some_and(|(_, d)| now.1 < d);
        match self.left_at.iter().find(|(k, _)| back && *k == now.0) {
            Some(&(_, offset)) => self.page.resume_at(offset),
            None => self.page.to_top(),
        }
    }
}

impl SourceUi {
    pub fn phone_screen(&self) -> Option<PhoneScreen> {
        self.phone.as_ref().map(|p| p.page.screen)
    }

    pub fn phone_targets(&self) -> &[(Cell, Rect)] {
        self.phone.as_ref().map(|p| p.page.targets()).unwrap_or(&[])
    }

    pub(crate) fn light_for(&mut self, key: Key) {
        if key != Key::Select {
            self.light();
        }
    }

    pub(crate) fn light(&mut self) {
        if let Some(p) = &mut self.phone {
            p.page.lit = true;
        }
    }

    pub(crate) fn pointed(&mut self, ed: &Editor, row: usize, via: FocusVia) {
        if let Some(p) = &mut self.phone {
            p.page.focus_at(row, 0, via);
            if via == FocusVia::Tap {
                p.page.lit = false;
            }
            p.followed = Some((discriminant(&ed.stage), row));
        }
    }

    pub(crate) fn phone_unlit(&self) -> bool {
        self.phone.as_ref().is_some_and(|p| !p.page.lit)
    }

    pub(crate) fn phone_scroll(&mut self, dy: f32, touch: bool) -> Option<bool> {
        let p = self.phone.as_mut()?;
        Some(p.page.scroll_by(dy, touch, p.design_scale))
    }

    pub(super) fn step_phone(&mut self, ed: &Editor, dt: f32, env: &Env) {
        phone_page::switch(&mut self.phone, env, "sources", Phone::new);
        if let Some(p) = &mut self.phone {
            p.design_scale = env.layout.scale;
            p.enter(&ed.stage);
            p.page.step(dt);
        }
    }

    pub(crate) fn entry_key(&mut self, key: Key, kb: &Keyboard) -> Option<Option<(usize, usize)>> {
        let p = self.phone.as_mut()?;
        match key {
            Key::Back => None,
            Key::Select => {
                let cell = match p.page.focused()? {
                    Cell::Done => KeyCell::Done,
                    Cell::Reveal => KeyCell::Toggle,
                    Cell::Row(_) => return Some(None),
                };
                Some(
                    (0..=kb.layout().row_count())
                        .flat_map(|r| (0..kb.layout().cols()).map(move |c| (r, c)))
                        .find(|&(r, c)| kb.cell(r, c) == Some(cell)),
                )
            }
            _ => {
                p.page.press(key);
                Some(None)
            }
        }
    }

    fn phone_parts(&self, ed: &Editor) -> Vec<Part> {
        let (title, sub) = self.title(ed);
        let mut parts = vec![Part::Title(title)];
        if !sub.is_empty() {
            parts.push(Part::Note(sub, false));
        }
        match &ed.stage {
            Stage::Pick { .. } => self.pick_parts(ed, &mut parts),
            Stage::Keyboard {
                keyboard, notice, ..
            } => {
                if let Some(n) = notice {
                    parts.push(Part::Note(n.clone(), true));
                }
                parts.push(Part::Field);
                if keyboard.field.is_secret() {
                    let label = keyboard.label(KeyCell::Toggle);
                    parts.push(Part::Button(Cell::Reveal, label, false));
                }
                parts.push(Part::Button(Cell::Done, keyboard.done_label.clone(), true));
            }
            _ => {
                parts.extend(
                    self.status_lines(ed)
                        .into_iter()
                        .map(|(line, error)| Part::Note(line, error)),
                );
                match &ed.stage {
                    Stage::QuickConnect { code, .. } => parts.push(match code {
                        Some(c) => Part::Code(c.clone()),
                        None => Part::Busy,
                    }),
                    Stage::Working { .. } => parts.push(Part::Busy),
                    _ => {}
                }
                parts.extend(self.rows(ed).into_iter().enumerate().map(|(i, r)| {
                    Part::Row(
                        i,
                        Entry {
                            title: r.title,
                            value: r.value,
                            detail: r.detail,
                            error: r.error,
                            pick: None,
                        },
                    )
                }));
            }
        }
        parts
    }

    fn pick_parts(&self, ed: &Editor, parts: &mut Vec<Part>) {
        let items = ed.pick_items();
        let detected = ed.detected().len();
        let summary = if ed.is_detecting() {
            Vec::new()
        } else {
            ed.search_summary()
        };
        let searched = detected > 0 || ed.is_detecting() || !summary.is_empty();
        let entry = |i: usize, item: PickItem| {
            let (_, title, value, detail) = pick_text(ed, item);
            Part::Row(
                i,
                Entry {
                    title,
                    value,
                    detail,
                    error: false,
                    pick: Some(item),
                },
            )
        };
        if searched {
            parts.push(Part::Heading(pick_heading(ed)));
            if ed.is_detecting() {
                parts.push(Part::Busy);
            }
        }
        parts.extend((0..detected).map(|i| entry(i, items[i])));
        parts.extend(summary.into_iter().map(|line| Part::Note(line, false)));
        parts.push(Part::Heading(kinds_heading(searched).into()));
        parts.extend((detected..items.len()).map(|i| entry(i, items[i])));
    }

    pub(super) fn paint_phone(&mut self, ed: &Editor, st: &mut Canvas, p: &mut Painter, env: &Env) {
        let Some(mut phone) = self.phone.take() else {
            return;
        };
        let parts = self.phone_parts(ed);
        let cells: Vec<Vec<Cell>> = parts
            .iter()
            .filter_map(Part::cell)
            .map(|c| vec![c])
            .collect();
        let start = match ed.keyboard() {
            Some(_) => cells.len().saturating_sub(1),
            None => ed.selected(),
        };
        phone.page.sync(cells, (0, 0));
        let w = phone.page.inner_w();
        let lit = phone.page.lit_cell();
        phone
            .page
            .layout(env, &mut |t: &mut Tree, _: &Responses, _: &Query| {
                build(t, &parts, w, lit)
            });
        let at = (discriminant(&ed.stage), ed.selected());
        if phone.followed != Some(at) {
            let via = if phone.page.lit {
                FocusVia::Key
            } else {
                FocusVia::Tap
            };
            phone.page.focus_at(start, 0, via);
            phone.followed = Some(at);
        }
        let skin = card_skin();
        let lit = phone.page.lit_cell();
        phone.page.paint(
            p,
            &mut self.hits,
            &mut |p, cell, _, r| {
                let Cell::Row(i) = cell else {
                    return;
                };
                ui::glass(p, r, CARD_RADIUS, 0.14);
                let pick = parts.iter().find_map(|part| match part {
                    Part::Row(n, e) if *n == i => e.pick,
                    _ => None,
                });
                if let Some(item) = pick {
                    let badge = Rect::new(r.x + ROW_PAD, r.y + (r.h - BADGE) * 0.5, BADGE, BADGE);
                    pick_badge(ed, st, p, badge, item, txt(0.95));
                }
            },
            &mut |p, targets| {
                for (cell, r) in targets {
                    if Some(*cell) == lit {
                        let radius = match cell {
                            Cell::Row(_) => CARD_RADIUS,
                            _ => r.h * 0.5,
                        };
                        glass_bench_ui::focus_ring(p, &skin, *r, radius, 1.0);
                    }
                }
            },
        );
        if let Some(kb) = ed.keyboard()
            && let Some(r) = phone.page.placed(FIELD)
        {
            let mut geom = None;
            let look = FieldLook {
                size: 18.0,
                pad: 18.0,
                focused: true,
                time: self.t,
                reduced: env.settings.reduced,
                placeholder: "",
            };
            phone.page.clipped(p, &mut |p| {
                ui::glass(p, r, r.h * 0.5, 0.24);
                geom = Some(text_widget::paint(st, p, r, &kb.field, &look));
            });
            let k = phone.page.screen.density / env.layout.scale;
            if let Some(g) = geom {
                self.hits.set_field(text_widget::scaled(g, k));
            }
        }
        self.phone = Some(phone);
    }
}

fn build(t: &mut Tree, parts: &[Part], w: f32, lit: Option<Cell>) {
    phone_page::root(t, w);
    for part in parts {
        match part {
            Part::Title(text) => {
                para(t, text, 22.0, w, false);
                space(t, 6.0);
            }
            Part::Heading(text) => {
                space(t, 10.0);
                para(t, text, 17.0, w, false);
                space(t, 8.0);
            }
            Part::Note(text, error) => {
                let b = para(t, text, 13.0, w, !error);
                if *error {
                    b.tint(rgb(Hue::Error.color()));
                }
                space(t, 6.0);
            }
            Part::Code(code) => {
                space(t, 10.0);
                para(t, code, 40.0, w, false);
                space(t, 10.0);
            }
            Part::Busy => {
                t.progress_busy().w(w).h(6.0);
                space(t, 10.0);
            }
            Part::Field => {
                space(t, 6.0);
                t.custom(FIELD, w, FIELD_H).flex(0.0);
                space(t, 12.0);
            }
            Part::Button(cell, text, primary) => {
                button(t, *cell, text, w, TOUCH, *primary, lit == Some(*cell));
                space(t, 10.0);
            }
            Part::Row(i, e) => {
                row(t, Cell::Row(*i), e, w);
                space(t, 8.0);
            }
        }
    }
    space(t, 24.0);
    t.end();
}

fn row(t: &mut Tree, cell: Cell, e: &Entry, w: f32) {
    let lead = if e.pick.is_some() {
        ROW_PAD * 2.0 + BADGE
    } else {
        ROW_PAD
    };
    let text_w = w - lead - ROW_PAD;
    t.row()
        .id(cell.id())
        .w(w)
        .min_h(ROW_MIN_H)
        .gap(Space::None)
        .align(Align::Center);
    t.spacer().w(lead).flex(0.0);
    t.col().w(text_w).gap(Space::None).flex(0.0);
    space(t, 8.0);
    para(t, &e.title, 16.0, text_w, false);
    if !e.value.is_empty() {
        para(t, &e.value, 14.0, text_w, false);
    }
    if !e.detail.is_empty() {
        let b = para(t, &e.detail, 13.0, text_w, !e.error);
        if e.error {
            b.tint(rgb(Hue::Error.color()));
        }
    }
    space(t, 8.0);
    t.end();
    t.end();
}
