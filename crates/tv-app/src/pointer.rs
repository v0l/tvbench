use tv_core::geom::Rect;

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

#[derive(Clone, Debug, Default)]
pub struct Hits {
    slots: Vec<Slot>,
    pub field: Option<FieldGeom>,
}

impl Hits {
    pub fn begin(&mut self) {
        self.slots.clear();
        self.field = None;
    }

    pub fn clear_slots(&mut self) {
        self.slots.clear();
        self.field = None;
    }

    pub fn item(&mut self, rect: Rect, clip: Option<Rect>, row: usize, col: usize) {
        self.add(rect, clip, Target::Item(row, col));
    }

    pub fn tab(&mut self, rect: Rect, i: usize) {
        self.add(rect, None, Target::Tab(i));
    }

    pub fn set_field(&mut self, geom: FieldGeom) {
        self.slots.push(Slot {
            rect: geom.rect,
            target: Target::Field,
        });
        self.field = Some(geom);
    }

    fn add(&mut self, rect: Rect, clip: Option<Rect>, target: Target) {
        let rect = match clip {
            Some(c) => match rect.intersect(&c) {
                Some(r) => r,
                None => return,
            },
            None => rect,
        };
        self.slots.push(Slot { rect, target });
    }

    pub fn at(&self, x: f32, y: f32) -> Option<Target> {
        self.slots
            .iter()
            .rev()
            .find(|s| s.rect.contains(x, y))
            .map(|s| s.target)
    }

    pub fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        let _ = x;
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
    pub vertical: bool,
    pub start: f32,
    pub size: f32,
    pub track: Rect,
}

pub trait Pointable {
    fn hits(&self) -> &Hits;
    fn focus_at(&mut self, row: usize, col: usize, env: &crate::app::Env) -> bool;
    fn nav(&mut self, n: tv_core::focus::Nav, env: &crate::app::Env) -> bool;
    fn scroll(&mut self, _at: (f32, f32), _dx: f32, _dy: f32, _env: &crate::app::Env) -> bool {
        false
    }
    fn type_ahead(&mut self, _c: char, _env: &crate::app::Env) -> bool {
        false
    }
    fn indicator(&self) -> Option<Indicator> {
        None
    }
}
