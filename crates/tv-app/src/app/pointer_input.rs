use tv_core::focus::{Key, KeyEvent, Nav};
use tv_core::geom::Rect;
use tv_core::input::{Command, Context, Device, Event, Point};
use tv_core::setup::machine::Event as SetupEvent;
use tv_core::text_field::{Edit, TextField};
use glass_bench_render::{Painter, TextStyle};

use super::{App, Page};
use crate::layout::Layout;
use crate::pointer::Pointable;
use glass_bench_core::router::{FieldGeom, Target};
use crate::stage::Stage;
use crate::ui::{self, INK, paper};

const INDICATOR_SECS: f32 = 1.2;
const HINT_SECS: f32 = 4.0;
const REHOVER_SECS: f32 = 0.7;
const NOISE_SLOP_PX: f32 = 6.0;
const MOTION_BURST_SECS: f32 = REHOVER_SECS;

impl App {
    pub fn input(&mut self, event: Event) {
        let left = matches!(event, Event::PointerLeft);
        let ctx = Context {
            text_field: self.text_entry_active(),
        };
        let commands = self.input.handle(event, ctx);
        self.run_commands(commands);
        self.drop_pointer_focus_if_left(left);
        if self.input.device() == Device::Keyboard {
            self.hint_age = 0.0;
        }
    }

    fn drop_pointer_focus_if_left(&mut self, left: bool) {
        if left && !self.playback.is_active() {
            self.drop_pointer_focus();
        }
    }

    pub fn hold_input_overlays(&mut self) {
        self.hold_overlays = true;
        self.hint_age = 0.0;
        self.scroll_age = 0.0;
    }

    pub fn input_tick(&mut self, dt: f32) {
        if !self.hold_overlays {
            self.hint_age += dt;
            self.scroll_age += dt;
        }
        let commands = self.input.tick(dt);
        self.run_commands(commands);
        if self.rehover > 0.0 {
            self.rehover -= dt;
            if self.input.device() == Device::Pointer {
                let at = self.input.pointer();
                self.hover(at);
            }
        }
    }

    pub fn device(&self) -> Device {
        if self.key_anchor.is_some() && self.input.device() == Device::Pointer {
            return Device::Keyboard;
        }
        self.input.device()
    }

    pub fn cursor_visible(&self) -> bool {
        crate::cursor_policy::CursorPolicy {
            kiosk: false,
            pointer_present: self.input.pointer_present(),
            idle_secs: if self.input.pointer_visible() {
                0.0
            } else {
                crate::cursor_policy::HIDE_AFTER_SECS
            },
            overlay_visible: self.playback.is_active() && self.controls.overlay.visible(),
        }
        .visible()
    }

    pub fn take_fullscreen_toggle(&mut self) -> bool {
        std::mem::take(&mut self.fullscreen_toggle)
    }

    pub fn ime_wanted(&self) -> bool {
        self.text_entry_active()
    }

    pub fn ime_area(&self) -> Option<Rect> {
        let g = self.field_geom()?;
        let lay = self.env.layout;
        let (x, y) = (g.text_x + g.caret_x, g.rect.y);
        let k = if lay.overscan > 0.0 {
            lay.content_scale()
        } else {
            1.0
        };
        let wx = (lay.w * 0.5 + (x - lay.w * 0.5) * k) * lay.scale;
        let wy = (lay.h * 0.5 + (y - lay.h * 0.5) * k) * lay.scale;
        Some(Rect::new(wx, wy, 4.0, g.rect.h * k * lay.scale))
    }

    pub fn text_entry_active(&self) -> bool {
        if let Some(s) = &self.setup {
            return s.in_text_entry();
        }
        if let Some(s) = &self.sources {
            return s.in_text_entry();
        }
        if let Some(n) = &self.network_view {
            return n.in_text_entry();
        }
        if let Some(p) = &self.panel {
            return p.keyboard().is_some();
        }
        self.details.is_empty()
            && !self.playback.is_active()
            && matches!(self.screen, Page::Search(_))
    }

    fn field_ref(&self) -> Option<&TextField> {
        if let Some(s) = &self.setup {
            return s.field();
        }
        if let Some(s) = &self.sources {
            return s.field();
        }
        if let Some(n) = &self.network_view {
            return n.field();
        }
        if let Some(p) = &self.panel {
            return p.field();
        }
        match &self.screen {
            Page::Search(s) if self.details.is_empty() => Some(&s.query),
            _ => None,
        }
    }

    fn field_geom(&self) -> Option<FieldGeom> {
        if let Some(s) = &self.setup {
            return s.hits().field_geom().cloned();
        }
        if let Some(s) = &self.sources {
            return s.hits().field_geom().cloned();
        }
        if let Some(n) = &self.network_view {
            return n.hits().field_geom().cloned();
        }
        if let Some(p) = &self.panel {
            return p.hits().field_geom().cloned();
        }
        match &self.screen {
            Page::Search(s) if self.details.is_empty() => s.hits().field_geom().cloned(),
            _ => None,
        }
    }

    pub fn slot_rect(&self, row: usize, col: usize) -> Option<tv_core::geom::Rect> {
        if let Some(s) = &self.setup {
            s.hits().rect_of(row, col)
        } else if let Some(s) = &self.sources {
            s.hits().rect_of(row, col)
        } else if let Some(n) = &self.network_view {
            n.hits().rect_of(row, col)
        } else if let Some(p) = &self.panel {
            p.hits().rect_of(row, col)
        } else {
            self.active_ref().hits().rect_of(row, col)
        }
    }

    pub fn focus_cells(&self) -> Vec<(usize, usize)> {
        let hits = if let Some(s) = &self.setup {
            s.hits()
        } else if let Some(s) = &self.sources {
            s.hits()
        } else if let Some(n) = &self.network_view {
            n.hits()
        } else if let Some(p) = &self.panel {
            p.hits()
        } else {
            self.active_ref().hits()
        };
        let mut cells: Vec<(usize, usize)> = hits.items().map(|(r, c, _)| (r, c)).collect();
        cells.sort();
        cells.dedup();
        cells
    }

    pub fn osk_focus(&self) -> Option<(usize, usize)> {
        let kb = if let Some(s) = &self.setup {
            s.setup.keyboard()
        } else {
            self.sources
                .as_ref()
                .and_then(|s| s.editor.keyboard())
                .or_else(|| self.network_view.as_ref().and_then(|n| n.keyboard()))
                .or_else(|| self.panel.as_ref().and_then(|p| p.keyboard()))
        }?;
        Some(kb.focus())
    }

    pub fn slot_center(&self, row: usize, col: usize) -> Option<Point> {
        let r = if let Some(s) = &self.setup {
            s.hits().rect_of(row, col)
        } else if let Some(s) = &self.sources {
            s.hits().rect_of(row, col)
        } else if let Some(n) = &self.network_view {
            n.hits().rect_of(row, col)
        } else if let Some(p) = &self.panel {
            p.hits().rect_of(row, col)
        } else {
            self.active_ref().hits().rect_of(row, col)
        }?;
        let lay = self.env.layout;
        let (mut x, mut y) = r.center();
        if lay.overscan > 0.0 {
            let k = lay.content_scale();
            x = lay.w * 0.5 + (x - lay.w * 0.5) * k;
            y = lay.h * 0.5 + (y - lay.h * 0.5) * k;
        }
        Some(Point {
            x: x * lay.scale,
            y: y * lay.scale,
        })
    }

    pub fn focused(&self) -> Option<(usize, usize)> {
        let f = match &self.screen {
            _ if self.details.last().is_some() => self.details.last()?.grid.focus(),
            Page::Home(v) => v.grid.focus(),
            Page::Search(v) => v.grid.focus(),
            Page::Settings(v) => v.active_grid().focus(),
            Page::Library(v) => v.grid.focus(),
            Page::Live(v) => v.grid.focus(),
        };
        Some((f.row, f.col))
    }

    pub fn setup_selected(&self) -> Option<usize> {
        if let Some(s) = &self.sources {
            return Some(s.editor.selected());
        }
        if let Some(n) = &self.network_view {
            return Some(n.selected());
        }
        self.setup.as_ref().map(|s| s.setup.selected())
    }

    pub fn field_text(&self) -> Option<String> {
        self.field_ref().map(|f| f.text().to_string())
    }

    pub fn field_caret(&self) -> Option<usize> {
        self.field_ref().map(|f| f.caret())
    }

    pub fn field_caret_x(&self) -> Option<f32> {
        self.field_geom().map(|g| g.text_x + g.caret_x)
    }

    pub fn field_char_point(&self, chars: usize) -> Option<Point> {
        let g = self.field_geom()?;
        let f = self.field_ref()?;
        let byte = f
            .text()
            .char_indices()
            .nth(chars)
            .map(|(b, _)| b)
            .unwrap_or(f.text().len());
        let edge = g.edges.iter().find(|(b, _)| *b == byte).map(|(_, e)| *e)?;
        let lay = self.env.layout;
        Some(Point {
            x: (g.text_x + edge) * lay.scale,
            y: (g.rect.y + g.rect.h * 0.5) * lay.scale,
        })
    }

    fn active(&mut self) -> (&mut dyn Pointable, &mut super::Env) {
        let env = &mut self.env;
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
        (view, env)
    }

    pub(crate) fn active_ref(&self) -> &dyn Pointable {
        if let Some(d) = self.details.last() {
            return d;
        }
        match &self.screen {
            Page::Home(v) => v.as_ref(),
            Page::Search(v) => v.as_ref(),
            Page::Settings(v) => v.as_ref(),
            Page::Library(v) => v.as_ref(),
            Page::Live(v) => v.as_ref(),
        }
    }

    fn to_design(&self, p: Point) -> (f32, f32) {
        let lay = self.env.layout;
        let (mut x, mut y) = (p.x / lay.scale, p.y / lay.scale);
        if lay.overscan > 0.0 {
            let k = lay.content_scale();
            x = lay.w * 0.5 + (x - lay.w * 0.5) / k;
            y = lay.h * 0.5 + (y - lay.h * 0.5) / k;
        }
        (x, y)
    }

    fn design_delta(&self, d: f32) -> f32 {
        let lay = self.env.layout;
        let k = if lay.overscan > 0.0 {
            lay.content_scale()
        } else {
            1.0
        };
        d / lay.scale / k
    }

    fn window_point(&self, x: f32, y: f32) -> Point {
        let lay = self.env.layout;
        let (mut x, mut y) = (x, y);
        if lay.overscan > 0.0 {
            let k = lay.content_scale();
            x = lay.w * 0.5 + (x - lay.w * 0.5) * k;
            y = lay.h * 0.5 + (y - lay.h * 0.5) * k;
        }
        Point {
            x: x * lay.scale,
            y: y * lay.scale,
        }
    }

    pub fn register_seek_bar(&mut self) {
        let bar = if self.playback.is_active() && self.controls.overlay.visible() {
            self.player_hits.seek.map(|r| {
                let a = self.window_point(r.x, r.y);
                let b = self.window_point(r.right(), r.bottom());
                tv_core::input::SeekBar {
                    x: a.x,
                    y: a.y,
                    w: b.x - a.x,
                    h: b.y - a.y,
                }
            })
        } else {
            None
        };
        self.input.set_seek_bar(bar);
    }

    fn player_context(&self) -> crate::overlay::Context {
        self.controls.context(&self.playback)
    }

    fn player_hover(&mut self, p: Point) {
        let (x, y) = self.to_design(p);
        let cx = self.player_context();
        if !self.controls.overlay.visible() {
            self.controls.overlay.show(&cx);
            return;
        }
        self.controls.overlay.idle = 0.0;
        let hits = self.player_hits.clone();
        if let Some(m) = self.controls.overlay.focus.menu() {
            if let Some((t, _)) = hits.tabs.iter().find(|(_, r)| r.contains(x, y)) {
                self.controls.overlay.focus = crate::overlay::Focus::Tabs(*t);
            } else if let Some((i, _)) = hits.menu.iter().find(|(_, r)| r.contains(x, y)) {
                self.controls.hold_scroll();
                self.controls.overlay.focus = crate::overlay::Focus::Menu(m, *i);
            }
            return;
        }
        if let Some(i) = hits.chips.iter().position(|(_, r)| r.contains(x, y)) {
            self.controls.overlay.focus = crate::overlay::Focus::Bar(i);
            self.controls.overlay.skip_focused = false;
            self.controls.overlay.card_focused = false;
        } else if hits.skip.is_some_and(|r| r.contains(x, y)) {
            self.controls.overlay.skip_focused = true;
        } else if hits.card.is_some_and(|r| r.contains(x, y)) {
            self.controls.overlay.card_focused = true;
        }
    }

    fn player_click(&mut self, p: Point) {
        let (x, y) = self.to_design(p);
        let hits = self.player_hits.clone();
        if !self.controls.overlay.visible() {
            let cx = self.player_context();
            if hits.skip.is_some_and(|r| r.contains(x, y))
                || hits.card.is_some_and(|r| r.contains(x, y))
            {
                self.controls.overlay.show(&cx);
            } else {
                self.press(Key::Select);
                return;
            }
        }
        if let Some(m) = self.controls.overlay.focus.menu() {
            if let Some((t, _)) = hits.tabs.iter().find(|(_, r)| r.contains(x, y)) {
                self.open_info_tab(*t);
            } else if let Some((i, _)) = hits.menu.iter().find(|(_, r)| r.contains(x, y)) {
                self.controls.overlay.focus = crate::overlay::Focus::Menu(m, *i);
                self.press(Key::Select);
            } else if !hits.menu_rect.is_some_and(|r| r.contains(x, y))
                || hits.panel_back.is_some_and(|r| r.contains(x, y))
            {
                self.press(Key::Back);
            }
            return;
        }
        if hits.programme.is_some_and(|r| r.contains(x, y)) {
            self.open_info_tab(crate::overlay::Menu::Programme);
            return;
        }
        if hits.skip.is_some_and(|r| r.contains(x, y)) {
            self.controls.overlay.skip_focused = true;
            self.press(Key::Select);
        } else if hits.card.is_some_and(|r| r.contains(x, y)) {
            self.controls.overlay.card_focused = true;
            self.press(Key::Select);
        } else if let Some(i) = hits.chips.iter().position(|(_, r)| r.contains(x, y)) {
            self.controls.overlay.skip_focused = false;
            self.controls.overlay.card_focused = false;
            self.controls.overlay.focus = crate::overlay::Focus::Bar(i);
            self.press(Key::Select);
        } else if !hits.bar.is_some_and(|r| r.contains(x, y)) {
            self.press(Key::Select);
        }
    }

    fn player_seek(&mut self, fraction: f32, released: bool) {
        let duration = self
            .playback
            .session
            .as_ref()
            .map(|s| s.duration)
            .unwrap_or(0.0);
        if duration <= 0.0 {
            return;
        }
        let t = (fraction.clamp(0.0, 1.0) as f64) * duration;
        let o = &mut self.controls.overlay;
        o.idle = 0.0;
        if !matches!(o.focus, crate::overlay::Focus::Seek) {
            o.focus = crate::overlay::Focus::Seek;
        }
        o.scrub = Some(t);
        if released {
            if let Some(t) = o.commit_scrub() {
                self.playback.player.seek_to(t);
                if let Some(s) = self.playback.session.as_mut() {
                    s.position = t;
                }
            }
            o.focus = crate::overlay::Focus::Bar(0);
            let cx = self.controls.context(&self.playback);
            self.controls.overlay.focus = crate::overlay::Focus::Bar(
                cx.chips
                    .iter()
                    .position(|c| *c == crate::overlay::Chip::PlayPause)
                    .unwrap_or(0),
            );
        }
    }

    fn run_commands(&mut self, commands: Vec<Command>) {
        if commands.is_empty() {
            return;
        }
        if self.wake() {
            return;
        }
        for c in commands {
            self.run(c);
        }
    }

    fn run(&mut self, cmd: Command) {
        match cmd {
            Command::Key(k, down) => {
                if down {
                    self.key_anchor = Some(self.input.pointer());
                    self.last_motion = None;
                    self.key_down(k);
                } else {
                    self.key_up(k);
                }
            }
            Command::Back => self.press(Key::Back),
            Command::Hover(p) => {
                if let Some(a) = self.key_anchor {
                    let burst = self
                        .last_motion
                        .is_some_and(|t| self.now - t < MOTION_BURST_SECS);
                    self.last_motion = Some(self.now);
                    if !burst && (a.x - p.x).hypot(a.y - p.y) < NOISE_SLOP_PX {
                        self.key_anchor = Some(p);
                        return;
                    }
                    self.key_anchor = None;
                }
                self.hover(p)
            }
            Command::Press { at, clicks } => {
                self.key_anchor = None;
                self.pointer_press(at, clicks)
            }
            Command::Drag(p) => {
                self.key_anchor = None;
                self.pointer_drag(p)
            }
            Command::Release { .. } => self.drag_field = false,
            Command::Click { at, clicks } => {
                self.key_anchor = None;
                if clicks == 1 {
                    self.pointer_press(at, 1);
                    self.drag_field = false;
                }
                self.click(at, clicks);
                self.drop_pointer_focus();
            }
            Command::LongSelect { at } => {
                if self.field_geom().is_some_and(|g| {
                    let (x, y) = self.to_design(at);
                    g.rect.contains(x, y)
                }) {
                    self.pointer_press(at, 2);
                    self.drag_field = false;
                    return;
                }
                self.hover(at);
                self.dispatch(KeyEvent::LongSelect);
            }
            Command::Scroll { at, dx, dy, touch } => {
                self.key_anchor = None;
                self.scroll(at, dx, dy, touch)
            }
            Command::Tab(forward) => self.navigate(Nav::Tab(forward)),
            Command::Jump(j) => self.navigate(Nav::Jump(j)),
            Command::TypeAhead(c) => {
                if self.setup.is_none()
                    && self.sources.is_none()
                    && self.network_view.is_none()
                    && !self.playback.is_active()
                {
                    let (v, env) = self.active();
                    v.type_ahead(c, env);
                }
            }
            Command::Edit(e) => self.apply_edit(e),
            Command::Submit => self.submit(),
            Command::Copy => {
                if let Some(t) = self.field_ref().and_then(|f| f.copy_text()) {
                    self.clipboard.set(&t);
                }
            }
            Command::Cut => {
                if let Some(t) = self.field_ref().and_then(|f| f.copy_text()) {
                    self.clipboard.set(&t);
                    self.apply_edit(Edit::Backspace { word: false });
                }
            }
            Command::Paste => {
                if let Some(t) = self.clipboard.get() {
                    self.apply_edit(Edit::Paste(t));
                }
            }
            Command::Seek { fraction, released } => {
                if self.playback.is_active() {
                    self.player_seek(fraction, released);
                }
            }
            Command::Fullscreen => self.fullscreen_toggle = true,
            Command::ToggleInfo => {
                log::debug!("info key reached the handler, playing {}", self.playback.is_active());
                self.toggle_info()
            }
            Command::Quit => self.quit = true,
            Command::OpenSearch => {
                if self.setup.is_none()
                    && self.sources.is_none()
                    && self.network_view.is_none()
                    && !self.playback.is_active()
                {
                    self.open_tab(0);
                }
            }
        }
    }

    fn apply_edit(&mut self, e: Edit) {
        if let Some(s) = &mut self.setup {
            s.handle(SetupEvent::Edit(e));
            return;
        }
        if let Some(s) = &mut self.sources {
            s.handle(tv_core::sources::editor::Event::Edit(e));
            return;
        }
        if let Some(n) = &mut self.network_view {
            n.edit(e);
            return;
        }
        if let Some(p) = &mut self.panel {
            p.edit(e);
            return;
        }
        if self.details.is_empty()
            && let Page::Search(s) = &mut self.screen
        {
            s.edit(e, &self.env.data);
        }
    }

    pub(super) fn submit(&mut self) {
        if let Some(s) = &mut self.setup {
            s.handle(SetupEvent::Submit);
            return;
        }
        if let Some(s) = &mut self.sources {
            s.handle(tv_core::sources::editor::Event::Submit);
            return;
        }
        if let Some(n) = &mut self.network_view {
            n.submit();
            return;
        }
        if let Some(p) = &mut self.panel {
            let out = p.submit();
            self.panel_outcome(out);
            return;
        }
        if let Page::Search(s) = &mut self.screen
            && self.details.is_empty()
        {
            s.focus_at(crate::view_search::KEY_ROWS, 0, &mut self.env);
        }
    }

    fn navigate(&mut self, n: Nav) {
        if self.playback.is_active() {
            match n {
                Nav::Jump(tv_core::focus::Jump::PageUp) => self.zap(1),
                Nav::Jump(tv_core::focus::Jump::PageDown) => self.zap(-1),
                _ => {}
            }
            return;
        }
        if let Some(s) = &mut self.setup {
            s.handle(SetupEvent::Nav(n));
            return;
        }
        if let Some(s) = &mut self.sources {
            s.nav(n);
            return;
        }
        if let Some(v) = &mut self.network_view {
            v.nav(n);
            return;
        }
        if let Some(p) = &mut self.panel {
            p.nav(n);
            return;
        }
        let (v, env) = self.active();
        v.nav(n, env);
    }

    fn hover(&mut self, p: Point) {
        if self.playback.is_active() {
            self.player_hover(p);
            return;
        }
        let (x, y) = self.to_design(p);
        if let Some(s) = &mut self.setup {
            if let Some(Target::Item(r, c)) = s.hits().at(x, y) {
                s.hits().hold_scroll();
                if s.in_text_entry() {
                    s.handle(SetupEvent::FocusCell(r, c));
                } else {
                    s.handle(SetupEvent::Highlight(r));
                }
            }
            return;
        }
        if let Some(s) = &mut self.sources {
            if let Some(Target::Item(r, c)) = s.hits().at(x, y) {
                s.focus_at(r, c);
            }
            return;
        }
        if let Some(v) = &mut self.network_view {
            if let Some(Target::Item(r, c)) = v.hits().at(x, y) {
                v.focus_at(r, c);
            }
            return;
        }
        if let Some(p) = &mut self.panel {
            if let Some(Target::Item(r, c)) = p.hits().at(x, y) {
                p.hits().hold_scroll();
                p.focus_cell(r, c);
            }
            return;
        }
        if let Some(i) = self.menu_hit(x, y) {
            self.focus_menu_tab(i);
            return;
        }
        let (v, env) = self.active();
        if let Some(Target::Item(r, c)) = v.hits().at(x, y) {
            env.pointer_focus = true;
            v.focus_at(r, c, env);
            env.pointer_focus = false;
            if self.shell.region == Some(crate::nav::Region::Menu) {
                self.focus_content();
            }
        }
    }

    pub fn describe_touch(&self, p: Point) -> String {
        let (x, y) = self.to_design(p);
        let hit = if let Some(s) = &self.sources {
            format!("sources {:?}", s.hits().at(x, y))
        } else if let Some(s) = &self.setup {
            format!("setup {:?}", s.hits().at(x, y))
        } else {
            format!("page {:?}", self.active_ref().hits().at(x, y))
        };
        format!("design {x:.0},{y:.0} scale {:.2} {hit}", self.env.layout.scale)
    }

    fn in_flow(&self) -> bool {
        self.setup.is_some()
            || self.sources.is_some()
            || self.network_view.is_some()
            || self.panel.is_some()
    }

    fn flow_hit(&self, x: f32, y: f32) -> Option<Target> {
        self.flow_hits().and_then(|h| h.at(x, y))
    }

    fn flow_row_pitch(&self) -> f32 {
        if self.setup.is_none()
            && self.sources.is_none()
            && self.network_view.is_none()
            && self.panel.is_some()
        {
            crate::panel::ROW_PITCH
        } else {
            104.0
        }
    }

    fn flow_busy(&self) -> bool {
        let stage = self
            .setup_editor()
            .or_else(|| self.sources_editor())
            .map(|e| &e.stage);
        matches!(
            stage,
            Some(
                tv_core::sources::editor::Stage::Working { .. }
                    | tv_core::sources::editor::Stage::QuickConnect { .. }
            )
        )
    }

    fn flow_click(&mut self, p: Point) {
        if self.flow_busy() {
            self.press(Key::Back);
            return;
        }
        let (x, y) = self.to_design(p);
        self.hover(p);
        if matches!(self.flow_hit(x, y), Some(Target::Item(..))) {
            self.press(Key::Select);
        }
    }

    fn click(&mut self, p: Point, clicks: u8) {
        if clicks > 1 {
            return;
        }
        if self.playback.is_active() {
            self.player_click(p);
            return;
        }
        let (x, y) = self.to_design(p);
        if self.back_hit.is_some_and(|r| r.contains(x, y)) && self.back_control_wanted() {
            self.press(Key::Back);
            return;
        }
        if self.in_flow() {
            self.flow_click(p);
            return;
        }
        if self.panel.is_some() {
            self.hover(p);
            let hit = self.panel.as_ref().and_then(|s| s.hits().at(x, y));
            if matches!(hit, Some(Target::Item(..))) {
                self.press(Key::Select);
            }
            return;
        }
        let hit = self.active_ref().hits().at(x, y);
        let hit = self.menu_hit(x, y).map(Target::Tab).or(hit);
        match hit {
            Some(Target::Item(r, c)) => {
                self.focus_content();
                {
                    let (v, env) = self.active();
                    env.pointer_focus = true;
                    v.focus_at(r, c, env);
                    env.pointer_focus = false;
                }
                self.dispatch(KeyEvent::Press(Key::Select));
            }
            Some(Target::Tab(i)) => {
                if i != self.destination().index() {
                    self.switch_tab(i);
                }
                self.focus_menu_tab(i);
            }
            _ => {}
        }
    }

    fn pointer_press(&mut self, p: Point, clicks: u8) {
        let (x, y) = self.to_design(p);
        let Some(geom) = self.field_geom() else {
            return;
        };
        if !geom.rect.contains(x, y) {
            return;
        }
        self.drag_field = true;
        let index = self.field_index(&geom, x);
        self.apply_edit(Edit::Caret {
            index,
            extend: false,
        });
        match clicks {
            2 => self.apply_edit(Edit::SelectWord),
            3 => self.apply_edit(Edit::SelectAll),
            _ => {}
        }
    }

    fn pointer_drag(&mut self, p: Point) {
        if !self.drag_field {
            return;
        }
        let (x, _) = self.to_design(p);
        if let Some(geom) = self.field_geom() {
            let index = self.field_index(&geom, x);
            self.apply_edit(Edit::Caret {
                index,
                extend: true,
            });
        }
    }

    fn field_index(&self, geom: &FieldGeom, x: f32) -> usize {
        let shown = geom.display_index_at(x);
        self.field_ref()
            .map(|f| f.index_from_display(shown))
            .unwrap_or(0)
    }

    fn flow_hits(&self) -> Option<&glass_bench_core::router::Hits> {
        if let Some(s) = &self.setup {
            Some(s.hits())
        } else if let Some(s) = &self.sources {
            Some(s.hits())
        } else if let Some(v) = &self.network_view {
            Some(v.hits())
        } else {
            self.panel.as_ref().map(|p| p.hits())
        }
    }

    pub fn flow_row_offset(&self) -> f32 {
        self.flow_hits().map(|h| h.row_offset()).unwrap_or(0.0)
    }

    fn scroll_flow_list(&mut self, dy: f32, touch: bool) {
        if self.playback.is_active() || self.text_entry_active() {
            return;
        }
        let rows = self.design_delta(dy) / self.flow_row_pitch();
        if let Some(hits) = self.flow_hits() {
            hits.scroll_rows(rows, touch, crate::ui::wheel_glide());
        }
    }

    fn player_scroll(&mut self, p: Point, _dx: f32, dy: f32, touch: bool) {
        let (x, y) = self.to_design(p);
        let dy = self.design_delta(dy);
        let Some(menu) = self.controls.overlay.focus.menu() else {
            return;
        };
        let areas = self.player_hits.list_area.clone();
        let Some(col) = areas.iter().position(|r| r.contains(x, y)) else {
            return;
        };
        self.controls.overlay.idle = 0.0;
        if menu == crate::overlay::Menu::Stats {
            self.controls.info_scroll[col.min(1)].scroll(dy, touch);
        } else {
            self.controls
                .menu_scroll
                .scroll(dy / crate::overlay_view::MENU_ROW_H, touch);
        }
    }

    fn scroll(&mut self, p: Point, dx: f32, dy: f32, touch: bool) {
        if self.in_flow() {
            self.scroll_flow_list(dy, touch);
            return;
        }
        if self.playback.is_active() {
            self.player_scroll(p, dx, dy, touch);
            return;
        }
        let at = self.to_design(p);
        let (dx, dy) = (self.design_delta(dx), self.design_delta(dy));
        let (v, env) = self.active();
        if v.scroll(at, dx, dy, touch, env) {
            self.scroll_age = 0.0;
            self.rehover = REHOVER_SECS;
        }
    }

    pub fn pushed_view_open(&self) -> bool {
        !self.playback.is_active()
            && (!self.details.is_empty()
                || self.panel.is_some()
                || self.setup.as_ref().is_some_and(|s| s.setup.can_go_back())
                || self.sources.is_some()
                || self.network_view.is_some()
                || matches!(&self.screen, Page::Live(v) if v.panel.is_some()))
    }

    pub fn back_control_wanted(&self) -> bool {
        ui::pointer_mode() && self.pushed_view_open()
    }

    pub fn back_control_rect(&self) -> Option<Rect> {
        self.back_hit
    }

    fn paint_back_control(&mut self, st: &mut Stage, p: &mut Painter, lay: &Layout) {
        let mut nav = glass_bench_core::nav::NavStack::new(());
        if self.back_control_wanted() {
            nav.push(());
        }
        let scale = glass_bench_core::Scale {
            factor: 1.0,
            width_dp: lay.w,
            height_dp: lay.h,
        };
        let mut skin = ui::skin();
        skin.theme.type_scale.button = 24.0;
        skin.theme.spacing.button_pad = 24.0;
        let pill = glass_bench_ui::back_pill_for(
            &nav,
            &mut st.r,
            &skin,
            &scale,
            lay.left().min(lay.w * 0.05),
            4.0,
        );
        if let Some(l) = &pill {
            glass_bench_ui::back_pill(p, &skin, l, 0.0);
        }
        self.back_hit = pill.map(|l| l.hit);
    }

    pub fn paint_input_overlays(&mut self, st: &mut Stage, p: &mut Painter, lay: &Layout) {
        self.paint_back_control(st, p, lay);
        if self.scroll_age < INDICATOR_SECS
            && self.setup.is_none()
            && self.sources.is_none()
            && self.network_view.is_none()
            && let Some(ind) = self.active_ref().indicator(&self.env)
        {
            let fade =
                (1.0 - (self.scroll_age - 0.7).max(0.0) / (INDICATOR_SECS - 0.7)).clamp(0.0, 1.0);
            let t = ind.track;
            p.fill(t, 3.0, paper(0.10 * fade));
            let h = t.h * ind.size;
            let y = t.y
                + (t.h - h) * ind.start.clamp(0.0, 1.0).min(1.0 - ind.size).max(0.0)
                    / (1.0 - ind.size).max(0.001);
            p.fill(Rect::new(t.x, y, t.w, h), 3.0, paper(0.55 * fade));
        }
        if self.env.settings.key_hints
            && self.input.device() == Device::Keyboard
            && self.hint_age < HINT_SECS
            && !self.playback.is_active()
        {
            let a = (1.0 - (self.hint_age - (HINT_SECS - 0.5)).max(0.0) / 0.5).clamp(0.0, 1.0);
            let hints = self.key_hints();
            paint_hints(st, p, lay, &hints, a);
        }
    }

    fn key_hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.text_entry_active() {
            if let Some(n) = self.remote_names {
                return vec![(n.select, "done"), (n.back, "back")];
            }
            return vec![
                ("Enter", "done"),
                ("Esc", "back"),
                ("Ctrl A", "select all"),
                ("Ctrl V", "paste"),
            ];
        }
        if let Some(n) = self.remote_names {
            return vec![(n.arrows, "move"), (n.select, "select"), (n.back, "back")];
        }
        let mut v = vec![
            ("Arrows", "move"),
            ("Enter", "select"),
            ("Esc", "back"),
            ("Tab", "next"),
        ];
        if self.setup.is_none() && self.sources.is_none() && self.network_view.is_none() {
            v.push(("/", "search"));
            v.push(("F11", "fullscreen"));
        }
        v
    }
}

fn paint_hints(
    st: &mut Stage,
    p: &mut Painter,
    lay: &Layout,
    hints: &[(&'static str, &'static str)],
    alpha: f32,
) {
    let cap = TextStyle::new(24.0, 700, INK);
    let label = TextStyle::new(26.0, 500, ui::txt(0.9));
    let mut sizes: Vec<(f32, f32)> = hints
        .iter()
        .map(|(k, l)| {
            (
                st.r.measure_text(k, &cap).width + 28.0,
                st.r.measure_text(l, &label).width,
            )
        })
        .collect();
    let room = lay.col_w().min(lay.w - 160.0) - 80.0;
    let total = |s: &[(f32, f32)]| s.iter().map(|(a, b)| a + 12.0 + b + 36.0).sum::<f32>();
    let mut n = hints.len();
    while n > 1 && total(&sizes[..n]) > room {
        n -= 1;
    }
    sizes.truncate(n);
    let w = total(&sizes) + 12.0;
    let top = if lay.h > 1400.0 { 150.0 } else { lay.h - 92.0 };
    let bar = Rect::new((lay.w - w) * 0.5, top, w, 68.0);
    p.push_alpha(alpha);
    ui::glass(p, bar, 34.0, 0.5);
    let mut x = bar.x + 24.0;
    for (i, (kw, lw)) in sizes.iter().enumerate() {
        let (k, l) = hints[i];
        let key = Rect::new(x, bar.y + 13.0, *kw, 42.0);
        p.fill(key, 12.0, paper(0.92));
        p.text(
            key.x + 14.0,
            key.y + 6.0,
            k,
            TextStyle::new(24.0, 700, INK).width(*kw),
        );
        p.text(
            key.right() + 12.0,
            bar.y + 18.0,
            l,
            TextStyle::new(26.0, 500, ui::txt(0.9)).width(*lw + 4.0),
        );
        x += kw + 12.0 + lw + 36.0;
    }
    p.pop_alpha();
}
