use glass_bench_core::focus::Nav;
use glass_bench_core::input::{Command, Context, Device, Event, Point, TouchPhase};
use glass_bench_core::router;
use glass_bench_core::text_field::{Edit, TextState};
use glass_bench_core::text_focus::KeyboardHint;

use super::App;
use crate::app::Page;

impl App {
    pub fn ime_wanted(&self) -> bool {
        match &self.screen {
            Page::Search(s) => s.phone_on() && s.phone_kb_open(),
            _ => self.text_entry_active(),
        }
    }

    pub fn ime_field(&self) -> Option<(KeyboardHint, TextState)> {
        if !self.ime_wanted() {
            return None;
        }
        let f = self.field_ref()?;
        Some((f.keyboard(), f.state()))
    }

    pub fn take_ime_show(&mut self) -> bool {
        std::mem::take(&mut self.ime_show)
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

    pub fn ime_area(&self) -> Option<glass_bench_core::geom::Rect> {
        if let Some(s) = self.phone_search() {
            let r = s.phone_field()?;
            let k = s.phone_screen_facts()?.density;
            return Some(glass_bench_core::geom::Rect::new(
                r.x * k,
                r.y * k,
                r.w * k,
                r.h * k,
            ));
        }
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
        Some(glass_bench_core::geom::Rect::new(
            wx,
            wy,
            4.0,
            g.rect.h * k * lay.scale,
        ))
    }

    pub fn input(&mut self, event: Event) {
        let left = matches!(event, Event::PointerLeft);
        let ctx = Context {
            text_field: self.text_entry_active(),
            multiline: false,
        };
        if let Event::Touch {
            phase: TouchPhase::Started,
            at,
            ..
        } = event
            && self.second_tap(at)
        {
            self.input.set_seek_bar(None);
        }
        if let Event::Touch { phase, .. } = &event
            && !self.playback.is_active()
            && let crate::app::Page::Live(v) = &mut self.screen
        {
            v.phone_touch(*phase);
        }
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
            self.pointer_over(at);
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

    fn in_page_view(&self) -> bool {
        self.setup.is_none()
            && self.sources.is_none()
            && self.network_view.is_none()
            && !self.playback.is_active()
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
                if !self.hover_guard.is_noise(p, self.now) {
                    self.pointer_over(p)
                }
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
            Command::LongSelect { at } => self.long_select(at),
            Command::PastePrimary { at } => {
                self.hover_guard.pointer_acted();
                self.paste_primary(at)
            }
            Command::Scroll { at, dx, dy, touch } => {
                self.hover_guard.pointer_acted();
                self.scroll(at, dx, dy, touch)
            }
            Command::Tab(forward) => self.navigate(Nav::Tab(forward)),
            Command::Jump(j) => self.navigate(Nav::Jump(j)),
            Command::TypeAhead(c) => {
                if self.in_page_view() {
                    let (_, pending) = self.with_top(|l| router::type_ahead(l, c));
                    self.finish(pending);
                }
            }
            Command::Edit(e) => self.apply_edit(e),
            Command::Submit => self.submit(),
            Command::Copy => self.copy_selection(),
            Command::Cut => {
                self.copy_selection();
                self.apply_edit(Edit::Backspace { word: false });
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
            Command::ToggleInfo => self.toggle_info(),
            Command::ToggleDebugOverlay => self.toggle_debug_osd(),
            Command::Green | Command::Yellow | Command::Blue => {}
            Command::Play
            | Command::Pause
            | Command::PlayPause
            | Command::Stop
            | Command::Rewind
            | Command::FastForward
            | Command::ChannelUp
            | Command::ChannelDown => self.media_command(cmd),
            Command::Quit => self.quit = true,
            Command::OpenSearch => {
                if self.in_page_view() {
                    self.open_tab(0);
                }
            }
        }
    }

    fn copy_selection(&mut self) {
        if let Some(t) = self.field_ref().and_then(|f| f.copy_text()) {
            self.clipboard.set(&t);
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
                Nav::Jump(glass_bench_core::focus::Jump::PageUp) => self.zap(1),
                Nav::Jump(glass_bench_core::focus::Jump::PageDown) => self.zap(-1),
                _ => {}
            }
            return;
        }
        let _ = self.with_top(|l| router::navigate(l, n));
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
}
