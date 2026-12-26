use glass_bench_core::focus::{Action, FocusGrid, Key, RowSpec};
use glass_bench_core::geom::Rect;
use glass_bench_core::router::Hits;
use glass_bench_core::scroll::{FocusVia, ScrollSnapshot, Scroller};
use glass_bench_render::Painter;
use glass_bench_ui::{Fx, Look, Skin, Stack, Surface, SurfaceStyle, Tone};
use glass_bench_widgets::tree::B;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Tree};
use tv_core::media::MediaItem;
use tv_core::scroll::ScrollSpec;

use crate::app::Env;
use crate::layout::PhoneScreen;
use crate::page::scroll_by;
use crate::pane::Pane;
use crate::stage::Stage;
use crate::ui;

pub const PAD: f32 = 16.0;
pub const TOUCH: f32 = 48.0;
pub const CARD_RADIUS: f32 = 14.0;
const TALL: f32 = 1_000_000.0;
const PAGE: Id = Id::new("phone-page");

pub type Under<'a, C> = &'a mut dyn FnMut(&mut Painter, C, (usize, usize), Rect);
pub type Over<'a, C> = &'a mut dyn FnMut(&mut Painter, &[(C, Rect)]);

pub trait PhoneCell: Copy + PartialEq {
    fn id(self) -> Id;
}

pub fn screen(env: &Env) -> Option<PhoneScreen> {
    crate::layout::phone_of(&env.layout, &env.screen)
}

pub trait HasScreen {
    fn screen_mut(&mut self) -> &mut PhoneScreen;
}

impl<C: PhoneCell> HasScreen for PhonePage<C> {
    fn screen_mut(&mut self) -> &mut PhoneScreen {
        &mut self.screen
    }
}

pub fn switch<T: HasScreen, F: FnOnce(PhoneScreen) -> T>(
    slot: &mut Option<Box<T>>,
    env: &Env,
    what: &str,
    make: F,
) {
    match screen(env) {
        Some(screen) => match slot {
            Some(p) => {
                *p.screen_mut() = screen;
            }
            None => {
                log::info!("{what} layout phone {screen:?}");
                *slot = Some(Box::new(make(screen)));
            }
        },
        None => {
            if slot.is_some() {
                let lay = env.layout;
                log::info!(
                    "{what} layout tv {}x{}",
                    lay.w * lay.scale,
                    lay.h * lay.scale
                );
                *slot = None;
            }
        }
    }
}

pub struct PhonePage<C> {
    pub screen: PhoneScreen,
    pub grid: FocusGrid,
    pub lit: bool,
    pub head: f32,
    pub foot: f32,
    scroll: Scroller,
    pull: Scroller,
    finger: bool,
    cells: Vec<Vec<C>>,
    targets: Vec<(C, Rect)>,
    reveal: Option<ScrollSpec>,
    resume: Option<f32>,
    frame: Frame,
    pane: Pane,
}

impl<C: PhoneCell> PhonePage<C> {
    pub fn new(screen: PhoneScreen) -> PhonePage<C> {
        PhonePage {
            screen,
            grid: FocusGrid::new(vec![RowSpec::strip(1)]),
            lit: false,
            head: 0.0,
            foot: 0.0,
            scroll: ui::scroller(),
            pull: ui::scroller(),
            finger: false,
            cells: Vec::new(),
            targets: Vec::new(),
            reveal: None,
            resume: None,
            frame: Frame::default(),
            pane: Pane::new(),
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.scroll.step(dt);
        self.pull.step(dt);
        self.pane.step(dt);
    }

    pub fn inner_w(&self) -> f32 {
        let s = &self.screen;
        (s.width - s.safe[0] - s.safe[2] - PAD * 2.0).max(TOUCH)
    }

    pub fn offset(&self) -> f32 {
        self.scroll.offset()
    }

    pub fn targets(&self) -> &[(C, Rect)] {
        &self.targets
    }

    pub fn sync(&mut self, cells: Vec<Vec<C>>, start: (usize, usize)) {
        if cells == self.cells {
            return;
        }
        let at = self.grid.focus();
        let held = self.focused();
        let same_shape = cells
            .iter()
            .map(Vec::len)
            .eq(self.cells.iter().map(Vec::len));
        let fresh = self.cells.is_empty();
        self.cells = cells;
        let moved = held.and_then(|h| {
            self.cells.iter().enumerate().find_map(|(row, line)| {
                let col = line.iter().position(|&c| c == h)?;
                Some((row, col))
            })
        });
        let (row, col) = match moved {
            Some(found) => found,
            None if !fresh && at.row < self.cells.len() => (at.row, at.col),
            None => start,
        };
        if !same_shape {
            self.grid =
                FocusGrid::new(self.cells.iter().map(|l| RowSpec::strip(l.len())).collect());
        }
        self.grid.set_focus(row, col);
    }

    pub fn focused(&self) -> Option<C> {
        let f = self.grid.focus();
        self.cells.get(f.row)?.get(f.col).copied()
    }

    pub fn lit_cell(&self) -> Option<C> {
        self.focused().filter(|_| self.lit)
    }

    pub fn press(&mut self, key: Key) -> Option<C> {
        self.lit = true;
        match self.grid.press(key) {
            Action::Moved => {
                if let Some(cell) = self.focused() {
                    self.follow(cell);
                }
                None
            }
            Action::Select => self.focused(),
            Action::LongSelect | Action::Blocked(_) | Action::Back => None,
        }
    }

    pub fn focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> bool {
        let moved = self.grid.focus_at(row, col);
        if via != FocusVia::Tap {
            self.lit = true;
        }
        if via == FocusVia::Key
            && self.grid.focus().row == row
            && let Some(cell) = self.focused()
        {
            self.follow(cell);
        }
        moved
    }

    fn follow(&mut self, cell: C) {
        let Some(spec) = self.reveal else {
            return;
        };
        let r = self.pane.ui.responses.get(cell.id()).rect;
        self.scroll.set_extent(spec.extent(), spec.view_height);
        let top = self.grid.focus().row == 0 && r.y + r.h <= spec.view_height;
        self.scroll.scroll_to(if top {
            0.0
        } else {
            tv_core::scroll::scroll_target(&spec, r.y, r.h)
        });
    }

    pub fn to_top(&mut self) {
        self.resume = None;
        self.scroll.restore(ScrollSnapshot { offset: 0.0 });
    }

    pub fn resume_at(&mut self, offset: f32) {
        self.resume = Some(offset);
    }

    pub fn scroll_by(&mut self, dy: f32, touch: bool, design_scale: f32) -> bool {
        let k = self.screen.density / design_scale;
        scroll_by(&mut self.scroll, dy / k, touch)
    }

    pub fn scale(&self) -> f32 {
        self.frame.k
    }

    pub fn window(&self) -> Rect {
        self.frame.window
    }

    pub fn reveal_span(&mut self, start: f32, size: f32) -> bool {
        let Some(spec) = self.reveal else {
            return false;
        };
        self.lit = true;
        self.scroll.set_extent(spec.extent(), spec.view_height);
        self.scroll
            .scroll_to(tv_core::scroll::scroll_target(&spec, start, size));
        true
    }

    pub fn scroll_or_pull(&mut self, dy: f32, touch: bool) -> bool {
        let dy = dy / self.frame.k.max(f32::EPSILON);
        let pulling = self.pulled() > 0.0;
        if touch && self.finger && (pulling || (dy < 0.0 && self.scroll.offset() <= 0.0)) {
            self.pull.drag_move(dy, 0.0);
            return true;
        }
        scroll_by(&mut self.scroll, dy, touch)
    }

    pub fn pulled(&self) -> f32 {
        (-self.pull.overscroll()).max(0.0)
    }

    pub fn pull_armed(&self) -> bool {
        let cap = self.pull.viewport() * self.pull.config().overscroll;
        cap > 0.0 && self.pulled() >= cap * 0.5
    }

    pub fn touch(&mut self, down: bool) -> bool {
        self.finger = down;
        let fire = !down && self.pull_armed();
        if !down {
            self.pull.drag_end(0.0);
        }
        fire
    }

    pub fn design_rect(&self, cell: C, design_scale: f32) -> Rect {
        let k = self.screen.density / design_scale;
        self.targets
            .iter()
            .find(|(c, _)| *c == cell)
            .map(|(_, r)| Rect::new(r.x * k, r.y * k, r.w * k, r.h * k))
            .unwrap_or_default()
    }

    pub fn layout(&mut self, env: &Env, build: &mut dyn FnMut(&mut Tree, &Responses, &Query)) {
        let [left, top, _, bottom] = self.screen.safe;
        let (w, h) = (self.screen.width, self.screen.height);
        let reduced = env.settings.reduced;
        let at = Rect::new(left + PAD, 0.0, self.inner_w(), TALL);
        self.pane.layout_with(look(), at, reduced, build);
        let top = top + self.head;
        let view_h = (h - top - self.foot).max(1.0);
        let under = if self.foot > 0.0 { 0.0 } else { bottom };
        let content = self.pane.ui.responses.get(PAGE).rect.h + under;
        self.pull.set_extent(view_h + 1.0, view_h);
        let k = self.screen.density / env.layout.scale;
        let anchor = env.layout.anchor_within(top * k, view_h * k);
        let spec = ScrollSpec::new(content, view_h, anchor)
            .end_at_anchor()
            .scroll_when_short();
        self.scroll.set_reduced(reduced);
        self.scroll
            .set_extent(if self.lit { spec.extent() } else { content }, view_h);
        if let Some(offset) = self.resume.take() {
            self.scroll.restore(ScrollSnapshot { offset });
        }
        self.reveal = Some(spec);
        self.frame = Frame {
            origin: (left + PAD, top - self.scroll.offset() + self.pulled()),
            window: Rect::new(0.0, top, w, view_h),
            k,
        };
    }

    pub fn placed(&self, id: Id) -> Option<Rect> {
        let r = self.pane.ui.responses.get(id).rect;
        let (x, y) = self.frame.origin;
        (r.w > 0.0).then(|| Rect::new(r.x + x, r.y + y, r.w, r.h))
    }

    pub fn clipped(&self, p: &mut Painter, draw: &mut dyn FnMut(&mut Painter)) {
        p.push_scale_about(0.0, 0.0, self.frame.k);
        p.push_clip(self.frame.window);
        draw(p);
        p.pop_clip();
        p.pop_transform();
    }

    pub fn paint(&mut self, p: &mut Painter, hits: &mut Hits, under: Under<C>, over: Over<C>) {
        let Frame { origin, window, k } = self.frame;
        let clip = Rect::new(0.0, window.y * k, window.w * k, window.h * k);
        hits.begin();
        self.targets.clear();
        p.push_scale_about(0.0, 0.0, k);
        p.push_clip(window);
        for (row, line) in self.cells.iter().enumerate() {
            for (col, &cell) in line.iter().enumerate() {
                let r = self.pane.ui.responses.get(cell.id()).rect;
                if r.w <= 0.0 {
                    continue;
                }
                let r = Rect::new(r.x + origin.0, r.y + origin.1, r.w, r.h);
                self.targets.push((cell, r));
                if r.bottom() < window.y || r.y > window.bottom() {
                    continue;
                }
                hits.item(
                    Rect::new(r.x * k, r.y * k, r.w * k, r.h * k),
                    Some(clip),
                    row,
                    col,
                );
                under(p, cell, (row, col), r);
            }
        }
        p.push_translate(origin.0, origin.1);
        self.pane.ui.paint(p);
        p.pop_transform();
        over(p, &self.targets);
        p.pop_clip();
        p.pop_transform();
    }
}

#[derive(Clone, Copy, Default)]
struct Frame {
    origin: (f32, f32),
    window: Rect,
    k: f32,
}

pub fn root(t: &mut Tree, w: f32) {
    t.col()
        .id(PAGE)
        .w(w)
        .gap(Space::None)
        .align(Align::Start)
        .align_self(Align::Start, Align::Start);
}

pub fn label(t: &mut Tree, text: &str, size: f32, w: f32) {
    t.label(text)
        .role(Role::Title)
        .text_size(size)
        .w(w)
        .h((size * 1.45).ceil())
        .wrap_lines(1);
}

pub fn soft(t: &mut Tree, text: &str, size: f32, w: f32) {
    t.label(text)
        .role(Role::Hint)
        .dim()
        .text_size(size)
        .w(w)
        .h((size * 1.45).ceil())
        .wrap_lines(1);
}

pub fn space(t: &mut Tree, h: f32) {
    t.spacer().h(h).flex(0.0);
}

pub fn art<C: PhoneCell>(t: &mut Tree, cell: C, w: f32, h: f32) {
    t.custom(cell.id(), w, h).flex(0.0);
}

pub fn button<'a, C: PhoneCell>(
    t: &'a mut Tree,
    cell: C,
    text: &str,
    w: f32,
    h: f32,
    on: bool,
    focused: bool,
) -> B<'a> {
    let b = t
        .button(cell.id(), text)
        .size(w, h)
        .flex(0.0)
        .selected(on)
        .passive();
    if focused {
        b.effects(focused_style())
    } else {
        b
    }
}

fn pill_fill(a: f32) -> Stack {
    Stack::new().with(Fx::Fill {
        tone: Tone::Paper,
        a,
    })
}

fn focused_style() -> SurfaceStyle {
    SurfaceStyle::new(pill_fill(0.22).with(Fx::Border {
        tone: Tone::Paper,
        w: 3.0,
        a: 1.0,
        grow: 3.0,
    }))
}

pub fn look() -> Look {
    let mut look = ui::look();
    look.theme.type_scale.button = 14.0;
    let mut pill = *look.style(Surface::Pill);
    pill.rest = pill_fill(0.09);
    pill.active = Some(pill_fill(0.95));
    look.set(Surface::Pill, pill);
    look
}

pub fn sheet_look() -> Look {
    let mut look = look();
    let t = &mut look.theme.type_scale;
    t.title = 20.0;
    t.hint = 14.0;
    t.caption = 13.0;
    t.display = 24.0;
    look
}

pub fn card_skin() -> Skin {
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

pub fn para<'a>(t: &'a mut Tree, text: &str, size: f32, w: f32, dim: bool) -> B<'a> {
    let b = t
        .label(text)
        .role(if dim { Role::Hint } else { Role::Title })
        .text_size(size)
        .w(w)
        .wrap_lines(u32::MAX as usize);
    if dim { b.dim() } else { b }
}

pub fn badges(st: &mut Stage, p: &mut Painter, item: &MediaItem, card: Rect) {
    let sk = ui::skin();
    let size = (22.0 * sk.theme.chip.text_ratio).round();
    let mut x = card.x + PAD;
    for b in item.badges().shown(tv_core::badges::MAX_BADGES) {
        let w = glass_bench_ui::pill_width(&mut st.r, &sk, &b.text, size);
        if x + w > card.right() - PAD {
            break;
        }
        ui::pill(st, p, x, card.y + 14.0, 22.0, &b.text, false);
        x += w + 6.0;
    }
}
