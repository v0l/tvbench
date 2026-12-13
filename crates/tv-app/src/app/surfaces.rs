use glass_bench_core::focus::{Key, Nav};
use glass_bench_core::input::Point;
use glass_bench_core::router::{Hits, Reaction, Surface};
use glass_bench_core::scroll::FocusVia;
use tv_core::setup::machine::Event as SetupEvent;
use tv_core::sources::editor::Event as EditorEvent;
use tv_core::text_field::{Edit, TextField};

use super::{App, Env, Page};
use crate::controls::Controls;
use crate::data::Data;
use crate::playback::Playback;
use crate::panel::{Panel, PanelOutcome};
use crate::pointer::Pointable;
use crate::view_home::Outcome;
use crate::view_network::NetworkView;
use crate::view_setup::SetupView;
use crate::view_sources::SourceFlow;

const FLOW_ROW_PITCH: f32 = 104.0;

#[derive(Default)]
pub(super) struct Pending {
    pub outcome: Option<Outcome>,
    pub panel: Option<PanelOutcome>,
    pub stop: Option<bool>,
    pub menu_back: bool,
}

pub(super) enum Top<'a> {
    Setup(&'a SetupView),
    Sources(&'a SourceFlow),
    Network(&'a NetworkView),
    Panel(&'a dyn Panel),
    Page(&'a dyn Pointable),
}

impl<'a> Top<'a> {
    pub fn hits(&self) -> &'a Hits {
        match self {
            Top::Setup(s) => s.hits(),
            Top::Sources(s) => s.hits(),
            Top::Network(n) => n.hits(),
            Top::Panel(p) => p.hits(),
            Top::Page(v) => v.hits(),
        }
    }

    pub fn field(&self) -> Option<&'a TextField> {
        match self {
            Top::Setup(s) => s.field(),
            Top::Sources(s) => s.field(),
            Top::Network(n) => n.field(),
            Top::Panel(p) => p.field(),
            Top::Page(v) => v.field(),
        }
    }

    pub fn is_flow(&self) -> bool {
        !matches!(self, Top::Page(_))
    }
}

struct SetupLayer<'a>(&'a mut SetupView);
struct SourcesLayer<'a>(&'a mut SourceFlow);
struct NetworkLayer<'a>(&'a mut NetworkView, &'a Env);
struct PanelLayer<'a>(&'a mut dyn Panel, &'a Env, &'a mut Pending);
struct PageLayer<'a>(&'a mut dyn Pointable, &'a mut Env, &'a mut Pending);
struct PlayerLayer<'a>(&'a mut Controls, &'a mut Playback, &'a Data, &'a mut Pending, Hits);
struct MenuLayer<'a>(&'a mut Pending, Hits);

impl Surface for PlayerLayer<'_> {
    fn hits(&self) -> &Hits {
        &self.4
    }
    fn focus_at(&mut self, _row: usize, _col: usize, _via: FocusVia) -> bool {
        false
    }
    fn navigate(&mut self, _n: Nav) -> bool {
        false
    }
    fn press(&mut self, key: Key) -> Reaction {
        if key == Key::Back {
            self.3.stop = Some(self.0.back(self.1, self.2));
            return Reaction::Handled;
        }
        Reaction::Ignored
    }
}

impl Surface for MenuLayer<'_> {
    fn hits(&self) -> &Hits {
        &self.1
    }
    fn focus_at(&mut self, _row: usize, _col: usize, _via: FocusVia) -> bool {
        false
    }
    fn navigate(&mut self, _n: Nav) -> bool {
        false
    }
    fn press(&mut self, key: Key) -> Reaction {
        if key == Key::Back {
            self.0.menu_back = true;
            return Reaction::Handled;
        }
        Reaction::Ignored
    }
}
fn scroll_flow(hits: &Hits, dy: f32, pitch: f32, touch: bool) -> bool {
    hits.scroll_rows(dy / pitch, touch, crate::ui::wheel_glide());
    true
}

impl Surface for SetupLayer<'_> {
    fn hits(&self) -> &Hits {
        self.0.hits()
    }
    fn focus_at(&mut self, row: usize, col: usize, _via: FocusVia) -> bool {
        self.0.hits().hold_scroll();
        if self.0.in_text_entry() {
            self.0.handle(SetupEvent::FocusCell(row, col));
        } else {
            self.0.handle(SetupEvent::Highlight(row));
        }
        true
    }
    fn navigate(&mut self, n: Nav) -> bool {
        self.0.handle(SetupEvent::Nav(n));
        true
    }
    fn press(&mut self, key: Key) -> Reaction {
        if key == Key::Back {
            self.0.back();
            return Reaction::Handled;
        }
        self.0.press(key);
        Reaction::Handled
    }
    fn scroll(&mut self, _at: Point, _dx: f32, dy: f32, touch: bool) -> bool {
        scroll_flow(self.0.hits(), dy, FLOW_ROW_PITCH, touch)
    }
    fn field(&self) -> Option<&TextField> {
        self.0.field()
    }
    fn edit(&mut self, e: Edit) -> bool {
        self.0.handle(SetupEvent::Edit(e));
        true
    }
    fn submit(&mut self) -> Reaction {
        self.0.handle(SetupEvent::Submit);
        Reaction::Submitted
    }
}

impl Surface for SourcesLayer<'_> {
    fn hits(&self) -> &Hits {
        self.0.hits()
    }
    fn focus_at(&mut self, row: usize, col: usize, _via: FocusVia) -> bool {
        self.0.focus_at(row, col)
    }
    fn navigate(&mut self, n: Nav) -> bool {
        self.0.nav(n);
        true
    }
    fn press(&mut self, key: Key) -> Reaction {
        if key == Key::Back {
            self.0.back();
            return Reaction::Handled;
        }
        self.0.press(key);
        Reaction::Handled
    }
    fn scroll(&mut self, _at: Point, _dx: f32, dy: f32, touch: bool) -> bool {
        scroll_flow(self.0.hits(), dy, FLOW_ROW_PITCH, touch)
    }
    fn field(&self) -> Option<&TextField> {
        self.0.field()
    }
    fn edit(&mut self, e: Edit) -> bool {
        self.0.handle(EditorEvent::Edit(e));
        true
    }
    fn submit(&mut self) -> Reaction {
        self.0.handle(EditorEvent::Submit);
        Reaction::Submitted
    }
}

impl Surface for NetworkLayer<'_> {
    fn hits(&self) -> &Hits {
        self.0.hits()
    }
    fn focus_at(&mut self, row: usize, col: usize, _via: FocusVia) -> bool {
        self.0.focus_at(row, col)
    }
    fn navigate(&mut self, n: Nav) -> bool {
        self.0.nav(n);
        true
    }
    fn press(&mut self, key: Key) -> Reaction {
        if key == Key::Back {
            self.0.back();
            return Reaction::Handled;
        }
        self.0.press(key, self.1);
        Reaction::Handled
    }
    fn close_keyboard(&mut self) -> bool {
        self.0.close_keyboard()
    }
    fn scroll(&mut self, _at: Point, _dx: f32, dy: f32, touch: bool) -> bool {
        scroll_flow(self.0.hits(), dy, FLOW_ROW_PITCH, touch)
    }
    fn field(&self) -> Option<&TextField> {
        self.0.field()
    }
    fn edit(&mut self, e: Edit) -> bool {
        self.0.edit(e);
        true
    }
    fn submit(&mut self) -> Reaction {
        self.0.submit();
        Reaction::Submitted
    }
}

impl Surface for PanelLayer<'_> {
    fn hits(&self) -> &Hits {
        self.0.hits()
    }
    fn focus_at(&mut self, row: usize, col: usize, _via: FocusVia) -> bool {
        self.0.hits().hold_scroll();
        self.0.focus_cell(row, col);
        true
    }
    fn navigate(&mut self, n: Nav) -> bool {
        self.0.nav(n);
        true
    }
    fn press(&mut self, key: Key) -> Reaction {
        self.0.hits().follow_focus();
        self.2.panel = Some(if key == Key::Back {
            self.0.back()
        } else {
            self.0.press(key, self.1)
        });
        Reaction::Handled
    }
    fn close_keyboard(&mut self) -> bool {
        self.0.hits().follow_focus();
        self.0.close_keyboard()
    }
    fn scroll(&mut self, _at: Point, _dx: f32, dy: f32, touch: bool) -> bool {
        scroll_flow(self.0.hits(), dy, crate::panel::ROW_PITCH, touch)
    }
    fn field(&self) -> Option<&TextField> {
        self.0.field()
    }
    fn edit(&mut self, e: Edit) -> bool {
        self.0.edit(e);
        true
    }
    fn submit(&mut self) -> Reaction {
        self.2.panel = Some(self.0.submit());
        Reaction::Submitted
    }
}

impl Surface for PageLayer<'_> {
    fn hits(&self) -> &Hits {
        self.0.hits()
    }
    fn focus_at(&mut self, row: usize, col: usize, via: FocusVia) -> bool {
        self.1.pointer_focus = via != FocusVia::Key;
        let moved = self.0.focus_at(row, col, self.1);
        self.1.pointer_focus = false;
        moved
    }
    fn navigate(&mut self, n: Nav) -> bool {
        self.0.nav(n, self.1)
    }
    fn press(&mut self, key: Key) -> Reaction {
        self.2.outcome = Some(if key == Key::Back {
            self.0.back(self.1)
        } else {
            self.0.key(key, self.1)
        });
        Reaction::Handled
    }
    fn scroll(&mut self, at: Point, dx: f32, dy: f32, touch: bool) -> bool {
        self.0.scroll((at.x, at.y), dx, dy, touch, self.1)
    }
    fn type_ahead(&mut self, c: char) -> bool {
        self.0.type_ahead(c, self.1)
    }
    fn field(&self) -> Option<&TextField> {
        self.0.field()
    }
    fn edit(&mut self, e: Edit) -> bool {
        self.0.edit(e, self.1);
        true
    }
    fn submit(&mut self) -> Reaction {
        self.2.outcome = Some(self.0.submit(self.1));
        Reaction::Submitted
    }
}

impl App {
    pub(super) fn top(&self) -> Top<'_> {
        if let Some(s) = &self.setup {
            return Top::Setup(s);
        }
        if let Some(s) = &self.sources {
            return Top::Sources(s);
        }
        if let Some(n) = &self.network_view {
            return Top::Network(n);
        }
        if let Some(p) = &self.panel {
            return Top::Panel(p.as_ref());
        }
        Top::Page(self.active_ref())
    }

    pub(super) fn with_top<R>(
        &mut self,
        f: impl FnOnce(&mut glass_bench_core::router::Layers) -> R,
    ) -> (R, Pending) {
        self.with_layers(false, f)
    }

    pub(super) fn with_back_top<R>(
        &mut self,
        f: impl FnOnce(&mut glass_bench_core::router::Layers) -> R,
    ) -> (R, Pending) {
        self.with_layers(true, f)
    }

    fn with_layers<R>(
        &mut self,
        back: bool,
        f: impl FnOnce(&mut glass_bench_core::router::Layers) -> R,
    ) -> (R, Pending) {
        let mut pending = Pending::default();
        let flow = self.setup.is_some()
            || self.sources.is_some()
            || self.network_view.is_some()
            || self.panel.is_some();
        if back && self.playback.is_active() {
            let layer = &mut PlayerLayer(
                &mut self.controls,
                &mut self.playback,
                &self.env.data,
                &mut pending,
                Hits::default(),
            );
            let result = f(&mut [layer]);
            return (result, pending);
        }
        if back
            && !flow
            && self.details.is_empty()
            && self.shell.region == Some(crate::nav::Region::Menu)
        {
            let result = f(&mut [&mut MenuLayer(&mut pending, Hits::default())]);
            return (result, pending);
        }
        let env = &mut self.env;
        let result = if let Some(s) = self.setup.as_deref_mut() {
            f(&mut [&mut SetupLayer(s)])
        } else if let Some(s) = self.sources.as_deref_mut() {
            f(&mut [&mut SourcesLayer(s)])
        } else if let Some(n) = self.network_view.as_deref_mut() {
            f(&mut [&mut NetworkLayer(n, env)])
        } else if let Some(p) = self.panel.as_deref_mut() {
            f(&mut [&mut PanelLayer(p, env, &mut pending)])
        } else {
            let view: &mut dyn Pointable = if let Some(d) = self.details.last_mut() {
                d
            } else {
                match &mut self.screen {
                    Page::Home(v) => v.as_mut(),
                    Page::Search(v) => v.as_mut(),
                    Page::Settings(v) => v.as_mut(),
                    Page::Library(v) => v.as_mut(),
                    Page::Live(v) => v.as_mut(),
                }
            };
            f(&mut [&mut PageLayer(view, env, &mut pending)])
        };
        (result, pending)
    }

    pub(super) fn finish(&mut self, pending: Pending) {
        if let Some(stop) = pending.stop {
            self.finish_playback_key(stop);
        }
        if pending.menu_back {
            self.menu_back();
        }
        if let Some(out) = pending.panel {
            self.panel_outcome(out);
        }
        if let Some(out) = pending.outcome {
            self.apply(out);
        }
    }
}
