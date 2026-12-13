use glass_bench_core::router::{Reaction, Surface};
use glass_bench_core::scroll::{ScrollSource, Scroller};
use tv_core::focus::Key;
use tv_core::geom::Rect;
use tv_core::text_field::Edit;

use crate::app::Env;
use crate::layout::Layout;
use crate::view_home::Outcome;

#[derive(Clone, Copy, Debug, Default)]
pub struct PageEnv {
    pub layout: Layout,
    pub reduced: bool,
    pub high_contrast: bool,
}

impl PageEnv {
    pub fn of(env: &Env) -> PageEnv {
        PageEnv {
            layout: env.layout,
            reduced: env.settings.reduced,
            high_contrast: env.settings.high_contrast,
        }
    }
}

pub trait Ambient {
    fn layout(&self) -> &Layout;
    fn reduced(&self) -> bool;
    fn high_contrast(&self) -> bool;
}

impl Ambient for PageEnv {
    fn layout(&self) -> &Layout {
        &self.layout
    }
    fn reduced(&self) -> bool {
        self.reduced
    }
    fn high_contrast(&self) -> bool {
        self.high_contrast
    }
}

impl Ambient for Env {
    fn layout(&self) -> &Layout {
        &self.layout
    }
    fn reduced(&self) -> bool {
        self.settings.reduced
    }
    fn high_contrast(&self) -> bool {
        self.settings.high_contrast
    }
}

pub enum Deferred {
    Key(Key),
    Back,
    Edit(Edit),
    TypeAhead(char),
}

#[derive(Default)]
pub struct PageIo {
    pub env: PageEnv,
    queue: Vec<Deferred>,
}

impl PageIo {
    pub fn defer(&mut self, d: Deferred) {
        self.queue.push(d);
    }

    pub fn press(&mut self, key: Key) -> Reaction {
        self.defer(if key == Key::Back {
            Deferred::Back
        } else {
            Deferred::Key(key)
        });
        Reaction::Handled
    }

    fn drain(&mut self) -> Vec<Deferred> {
        std::mem::take(&mut self.queue)
    }
}

pub fn scroll_by(scroller: &mut Scroller, delta: f32, touch: bool) -> bool {
    if touch {
        return scroller.scroll_by(ScrollSource::TouchDrag, delta);
    }
    let before = scroller.target();
    scroller.scroll_to_with(before + delta, crate::ui::wheel_glide());
    scroller.target() != before
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollBar {
    pub at: f32,
    pub len: f32,
    pub track: Rect,
}

impl ScrollBar {
    pub fn of(scroller: &Scroller, track: Rect) -> Option<ScrollBar> {
        let min_thumb = crate::ui::skin().theme.list.min_thumb;
        let (at, len) = scroller.thumb(track.h, min_thumb)?;
        Some(ScrollBar { at, len, track })
    }

    pub fn thumb(&self) -> Rect {
        Rect::new(self.track.x, self.track.y + self.at, self.track.w, self.len)
    }

    pub fn content_per_view(&self) -> f32 {
        self.track.h / self.len.max(1.0)
    }
}

pub trait PageSurface: Surface {
    fn io(&mut self) -> &mut PageIo;

    fn apply_key(&mut self, key: Key, env: &mut Env) -> Outcome;

    fn apply_back(&mut self, _env: &mut Env) -> Outcome {
        Outcome::Back
    }

    fn apply_edit(&mut self, _e: Edit, _env: &mut Env) {}

    fn apply_type_ahead(&mut self, _c: char, _env: &mut Env) {}

    fn scroll_bar(&self, _layout: &Layout) -> Option<ScrollBar> {
        None
    }

    fn bind(&mut self, env: &Env) {
        self.io().env = PageEnv::of(env);
    }

    fn settle(&mut self, env: &mut Env) -> Option<Outcome> {
        let mut first = None;
        for d in self.io().drain() {
            let out = match d {
                Deferred::Key(k) => self.apply_key(k, env),
                Deferred::Back => self.apply_back(env),
                Deferred::Edit(e) => {
                    self.apply_edit(e, env);
                    Outcome::None
                }
                Deferred::TypeAhead(c) => {
                    self.apply_type_ahead(c, env);
                    Outcome::None
                }
            };
            if first.is_none() {
                first = Some(out);
            }
        }
        first
    }
}
