use tv_core::focus::{Key, Nav};
use tv_core::geom::Rect;
use tv_core::text_field::{Edit, TextField};

use crate::app::Env;
use crate::view_home::Outcome;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Item(usize, usize),
    Tab(usize),
    Field,
}

#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub rect: Rect,
    pub target: Target,
}

#[derive(Clone, Debug)]
pub struct FieldGeom {
    pub rect: Rect,
    pub text_x: f32,
    pub caret_x: f32,
    pub edges: Vec<(usize, f32)>,
}

impl FieldGeom {
    pub fn display_index_at(&self, x: f32) -> usize {
        let rel = x - self.text_x;
        let mut best = (0usize, f32::MAX);
        for (byte, edge) in &self.edges {
            let d = (edge - rel).abs();
            if d < best.1 {
                best = (*byte, d);
            }
        }
        best.0
    }
}

#[derive(Clone, Debug)]
pub struct Hits {
    slots: Vec<Slot>,
    pub field: Option<FieldGeom>,
    rows: std::cell::RefCell<glass_bench_core::scroll::Scroller>,
    hold: std::cell::Cell<bool>,
}

impl Default for Hits {
    fn default() -> Self {
        Hits {
            slots: Vec::new(),
            field: None,
            rows: std::cell::RefCell::new(crate::ui::scroller()),
            hold: std::cell::Cell::new(false),
        }
    }
}

impl Hits {
    pub fn row_scroller(&self) -> std::cell::RefMut<'_, glass_bench_core::scroll::Scroller> {
        self.rows.borrow_mut()
    }

    pub fn row_offset(&self) -> f32 {
        self.rows.borrow().offset()
    }

    pub fn follow_rows(&self, target: f32, count: usize, shown: usize, reduced: bool) -> f32 {
        let mut s = self.rows.borrow_mut();
        s.set_reduced(reduced);
        s.set_extent(count as f32, shown as f32);
        if !self.hold.get() {
            s.scroll_to(target);
        }
        s.offset()
    }

    pub fn scroll_rows(&self, delta_rows: f32, touch: bool) -> bool {
        let mut s = self.rows.borrow_mut();
        self.hold.set(true);
        if touch {
            return s.scroll_by(glass_bench_core::scroll::ScrollSource::TouchDrag, delta_rows);
        }
        let before = s.target();
        s.scroll_to_with(before + delta_rows, crate::ui::wheel_glide());
        s.target() != before
    }

    pub fn step_rows(&self, dt: f32) {
        self.rows.borrow_mut().step(dt);
    }

    pub fn reset_rows(&self) {
        self.rows
            .borrow_mut()
            .restore(glass_bench_core::scroll::ScrollSnapshot { offset: 0.0 });
        self.hold.set(false);
    }

    pub fn hold_scroll(&self) {
        self.hold.set(true);
    }

    pub fn follow_focus(&self) {
        self.hold.set(false);
    }

    pub fn held(&self) -> bool {
        self.hold.get()
    }

    pub fn begin(&mut self) {
        self.slots.clear();
        self.field = None;
    }

    pub fn item(&mut self, rect: Rect, clip: Option<Rect>, row: usize, col: usize) {
        self.push(rect, clip, Target::Item(row, col));
    }

    pub fn tabs(&mut self, rects: &[Rect]) {
        for (i, r) in rects.iter().enumerate() {
            self.push(*r, None, Target::Tab(i));
        }
    }

    fn push(&mut self, rect: Rect, clip: Option<Rect>, target: Target) {
        let rect = match clip {
            Some(c) => match rect.intersect(&c) {
                Some(r) => r,
                None => return,
            },
            None => rect,
        };
        self.slots.push(Slot { rect, target });
    }

    pub fn set_field(&mut self, geom: FieldGeom) {
        self.slots.push(Slot {
            rect: geom.rect,
            target: Target::Field,
        });
        self.field = Some(geom);
    }

    pub fn at(&self, x: f32, y: f32) -> Option<Target> {
        self.slots
            .iter()
            .rev()
            .find(|s| s.rect.contains(x, y))
            .map(|s| s.target)
    }

    pub fn row_at(&self, y: f32) -> Option<usize> {
        self.slots.iter().rev().find_map(|s| match s.target {
            Target::Item(r, _) if y >= s.rect.y && y <= s.rect.bottom() => Some(r),
            _ => None,
        })
    }

    pub fn rect_of(&self, row: usize, col: usize) -> Option<Rect> {
        self.slots
            .iter()
            .find(|s| s.target == Target::Item(row, col))
            .map(|s| s.rect)
    }

    pub fn items_tabs(&self) -> impl Iterator<Item = (usize, Rect)> + '_ {
        self.slots.iter().filter_map(|s| match s.target {
            Target::Tab(i) => Some((i, s.rect)),
            _ => None,
        })
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn items(&self) -> impl Iterator<Item = (usize, usize, Rect)> + '_ {
        self.slots.iter().filter_map(|s| match s.target {
            Target::Item(r, c) => Some((r, c, s.rect)),
            _ => None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Indicator {
    pub start: f32,
    pub size: f32,
    pub track: Rect,
}

impl Indicator {
    pub fn of(offset: f32, max: f32, view: f32, track: Rect) -> Option<Indicator> {
        if max <= 0.0 {
            return None;
        }
        let total = max + view;
        Some(Indicator {
            start: (offset / total).clamp(0.0, 1.0),
            size: (view / total).clamp(0.05, 1.0),
            track,
        })
    }
}

pub trait Pointable {
    fn hits(&self) -> &Hits;
    fn focus_at(&mut self, row: usize, col: usize, env: &mut Env) -> bool;
    fn nav(&mut self, n: Nav, env: &mut Env) -> bool;
    fn key(&mut self, key: Key, env: &mut Env) -> Outcome;
    fn scroll(
        &mut self,
        _at: (f32, f32),
        _dx: f32,
        _dy: f32,
        _direct: bool,
        _env: &mut Env,
    ) -> bool {
        false
    }
    fn type_ahead(&mut self, _c: char, _env: &mut Env) -> bool {
        false
    }
    fn indicator(&self, _env: &Env) -> Option<Indicator> {
        None
    }
    fn wants_pointer(&self) -> bool {
        true
    }
    fn field(&self) -> Option<&TextField> {
        None
    }
    fn edit(&mut self, _e: Edit, _env: &mut Env) {}
    fn submit(&mut self, _env: &mut Env) -> Outcome {
        Outcome::None
    }
}
