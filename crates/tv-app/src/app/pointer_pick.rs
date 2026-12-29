use glass_bench_core::focus::{Key, KeyEvent};
use glass_bench_core::input::Point;
use glass_bench_core::router::{self, Target};
use glass_bench_core::text_field::Edit;

use super::App;
use crate::app::Page;

impl App {
    pub(super) fn pointer_over(&mut self, p: Point) {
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

    pub(super) fn click(&mut self, p: Point, clicks: u8) {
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
        if let Some(i) = self.menu_hit(x, y) {
            if i != self.destination().index() {
                self.switch_tab(i);
            }
            self.focus_menu_tab(i);
            return;
        }
        match self.top().hits().at(x, y) {
            Some(Target::Item(..)) => {
                self.focus_content();
                let at = Point { x, y };
                let _ = self.with_top(|l| router::hover(l, at));
                self.dispatch(KeyEvent::Press(Key::Select));
            }
            Some(Target::Tab(_)) => {
                self.focus_content();
                let at = Point { x, y };
                let mut text = glass_bench_core::text_focus::TextFocus::new();
                let (_, pending) = self.with_top(|l| router::click(l, &mut text, at));
                self.finish(pending);
            }
            _ => {}
        }
    }

    fn on_field(&self, at: Point) -> bool {
        let (x, y) = self.to_design(at);
        self.field_geom().is_some_and(|g| g.rect.contains(x, y))
    }

    pub(super) fn paste_primary(&mut self, at: Point) {
        if !self.on_field(at) {
            return;
        }
        self.pointer_press(at, 1);
        self.drag_field = false;
        if let Some(t) = self.clipboard.primary() {
            self.apply_edit(Edit::Paste(t));
        }
    }

    pub(super) fn long_select(&mut self, at: Point) {
        if self.on_field(at) {
            self.pointer_press(at, 2);
            self.drag_field = false;
            return;
        }
        self.pointer_over(at);
        self.dispatch(KeyEvent::LongSelect);
    }

    pub(super) fn pointer_press(&mut self, p: Point, clicks: u8) {
        if self.playback.is_active() && !self.top().is_flow() {
            return;
        }
        let (x, y) = self.to_design(p);
        let (routed, pending) = self.with_top(|l| router::field_press(l, Point { x, y }, clicks));
        self.finish(pending);
        if routed == router::Routed::Handled {
            self.drag_field = true;
            self.ime_show = true;
            if let Page::Search(s) = &mut self.screen
                && s.phone_on()
            {
                s.kb_reopen();
            }
        }
    }

    pub(super) fn pointer_drag(&mut self, p: Point) {
        if !self.drag_field {
            return;
        }
        let (x, y) = self.to_design(p);
        let (_, pending) = self.with_top(|l| router::field_drag(l, Point { x, y }));
        self.finish(pending);
    }
}
