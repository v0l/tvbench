use tv_core::focus::{Key, KeyEvent, Nav};
use tv_core::geom::Rect;
use tv_core::input::{Command, Context, Device, Event, Point};
use tv_core::text_field::{Edit, TextField};
use glass_bench_render::{Painter, TextStyle};

use super::surfaces::page_ref;
use super::{App, Page};
use crate::page::PageSurface;
use crate::layout::Layout;
use glass_bench_core::router::{self, FieldGeom, Target};
use crate::stage::Stage;
use crate::ui::{self, INK, paper};

const INDICATOR_SECS: f32 = 1.2;
const HINT_SECS: f32 = 4.0;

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
        if self.hover_guard.tick(dt) && self.input.device() == Device::Pointer {
            let at = self.input.pointer();
            self.hover(at);
        }
    }

    pub fn device(&self) -> Device {
        if self.hover_guard.keyboard_owns_focus() && self.input.device() == Device::Pointer {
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
        let top = self.top();
        top.field().is_some() && (top.is_flow() || !self.playback.is_active())
    }

    fn field_ref(&self) -> Option<&TextField> {
        self.top().field()
    }

    fn field_geom(&self) -> Option<FieldGeom> {
        self.top().hits().field_geom().cloned()
    }

    pub fn slot_rect(&self, row: usize, col: usize) -> Option<tv_core::geom::Rect> {
        self.top().hits().rect_of(row, col)
    }

    pub fn focus_cells(&self) -> Vec<(usize, usize)> {
        let mut cells: Vec<(usize, usize)> =
            self.top().hits().items().map(|(r, c, _)| (r, c)).collect();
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
        let r = self.top().hits().rect_of(row, col)?;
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

    pub(crate) fn active_ref(&self) -> &dyn PageSurface {
        page_ref(&self.details, &self.screen)
    }

    pub(super) fn to_design(&self, p: Point) -> (f32, f32) {
        let lay = self.env.layout;
        let (mut x, mut y) = (p.x / lay.scale, p.y / lay.scale);
        if lay.overscan > 0.0 {
            let k = lay.content_scale();
            x = lay.w * 0.5 + (x - lay.w * 0.5) / k;
            y = lay.h * 0.5 + (y - lay.h * 0.5) / k;
        }
        (x, y)
    }

    pub(super) fn design_delta(&self, d: f32) -> f32 {
        let lay = self.env.layout;
        let k = if lay.overscan > 0.0 {
            lay.content_scale()
        } else {
            1.0
        };
        d / lay.scale / k
    }

    pub(super) fn window_point(&self, x: f32, y: f32) -> Point {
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
                    self.hover_guard.key_pressed(self.input.pointer());
                    self.key_down(k);
                } else {
                    self.key_up(k);
                }
            }
            Command::Back => self.back_pressed(),
            Command::Hover(p) => {
                if self.hover_guard.is_noise(p, self.now) {
                    return;
                }
                self.hover(p)
            }
            Command::Press { at, clicks } => {
                self.hover_guard.pointer_acted();
                self.pointer_press(at, clicks)
            }
            Command::Drag(p) => {
                self.hover_guard.pointer_acted();
                self.pointer_drag(p)
            }
            Command::Release { .. } => self.drag_field = false,
            Command::Click { at, clicks } => {
                self.hover_guard.pointer_acted();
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
                self.hover_guard.pointer_acted();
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
                    let (_, pending) = self.with_top(|l| router::type_ahead(l, c));
                    self.finish(pending);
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

    pub(super) fn apply_edit(&mut self, e: Edit) {
        if self.playback.is_active() && !self.top().is_flow() {
            return;
        }
        let mut text = glass_bench_core::text_focus::TextFocus::new();
        let (_, pending) = self.with_top(|l| router::edit(l, &mut text, e));
        self.finish(pending);
    }

    pub(super) fn submit(&mut self) {
        let (_, pending) = self.with_top(|l| router::submit(l));
        self.finish(pending);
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
        let _ = self.with_top(|l| router::navigate(l, n));
    }

    fn hover(&mut self, p: Point) {
        if self.playback.is_active() {
            self.player_hover(p);
            return;
        }
        let (x, y) = self.to_design(p);
        if !self.top().is_flow()
            && let Some(i) = self.menu_hit(x, y)
        {
            self.focus_menu_tab(i);
            return;
        }
        let on_item = matches!(self.top().hits().at(x, y), Some(Target::Item(..)));
        let at = Point { x, y };
        let _ = self.with_top(|l| router::hover(l, at));
        if on_item && !self.top().is_flow() && self.shell.region == Some(crate::nav::Region::Menu) {
            self.focus_content();
        }
    }

    pub fn describe_touch(&self, p: Point) -> String {
        let (x, y) = self.to_design(p);
        format!(
            "design {x:.0},{y:.0} scale {:.2} {:?}",
            self.env.layout.scale,
            self.top().hits().at(x, y)
        )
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
            self.back_pressed();
            return;
        }
        let (x, y) = self.to_design(p);
        let mut text = glass_bench_core::text_focus::TextFocus::new();
        let (_, pending) = self.with_top(|l| router::click(l, &mut text, Point { x, y }));
        self.finish(pending);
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
            self.back_pressed();
            return;
        }
        if self.top().is_flow() {
            self.flow_click(p);
            return;
        }
        let hit = self.top().hits().at(x, y);
        let hit = self.menu_hit(x, y).map(Target::Tab).or(hit);
        match hit {
            Some(Target::Item(..)) => {
                self.focus_content();
                let at = Point { x, y };
                let _ = self.with_top(|l| router::hover(l, at));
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

    pub fn flow_row_offset(&self) -> f32 {
        let top = self.top();
        if top.is_flow() { top.hits().row_offset() } else { 0.0 }
    }

    fn scroll(&mut self, p: Point, dx: f32, dy: f32, touch: bool) {
        let flow = self.top().is_flow();
        if flow && (self.playback.is_active() || self.text_entry_active()) {
            return;
        }
        if !flow && self.playback.is_active() {
            self.player_scroll(p, dx, dy, touch);
            return;
        }
        let (x, y) = self.to_design(p);
        let (dx, dy) = (self.design_delta(dx), self.design_delta(dy));
        let at = Point { x, y };
        let (routed, _) = self.with_top(|l| router::scroll(l, at, dx, dy, touch));
        if !flow && routed == router::Routed::Handled {
            self.scroll_age = 0.0;
            self.hover_guard.content_moved();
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
            && let Some(bar) = self.active_ref().scroll_bar(&self.env.layout)
        {
            let fade =
                (1.0 - (self.scroll_age - 0.7).max(0.0) / (INDICATOR_SECS - 0.7)).clamp(0.0, 1.0);
            ui::scroll_bar_fill(p, bar.track, bar.thumb(), fade);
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
