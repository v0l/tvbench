use glass_bench_core::focus::Key;
use glass_bench_core::gestures::TAP_MAX_SECS;
use glass_bench_core::input::{Device, Point};
use glass_bench_core::scale::DOUBLE_TAP_DP;

use super::App;

impl App {
    pub fn register_seek_bar(&mut self) {
        let bar = if self.playback.is_active() && self.controls.overlay.visible() {
            self.player_hits.seek.map(|r| {
                let a = self.window_point(r.x, r.y);
                let b = self.window_point(r.right(), r.bottom());
                glass_bench_core::input::SeekBar {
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

    pub(super) fn player_hover(&mut self, p: Point) {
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

    pub(super) fn player_click(&mut self, p: Point) {
        if self.input.device() == Device::Touch && self.player_touch(p) {
            return;
        }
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
                self.back_pressed();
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

    fn player_touch(&mut self, p: Point) -> bool {
        let (x, y) = self.to_design(p);
        let hits = self.player_hits.clone();
        if self.controls.overlay.focus.menu().is_some() {
            return false;
        }
        let on_control = hits.chips.iter().any(|(_, r)| r.contains(x, y))
            || hits.skip.is_some_and(|r| r.contains(x, y))
            || hits.card.is_some_and(|r| r.contains(x, y))
            || hits.programme.is_some_and(|r| r.contains(x, y))
            || hits.seek.is_some_and(|r| r.contains(x, y));
        if on_control {
            self.controls.tap = None;
            return false;
        }
        let on_bar = hits.bar.is_some_and(|r| r.contains(x, y));
        let double = !on_bar
            && self.controls.tap.is_some_and(|(t, tx, ty)| {
                let reach = self.env.screen.density * DOUBLE_TAP_DP;
                self.now - t <= TAP_MAX_SECS
                    && ((p.x - tx).powi(2) + (p.y - ty).powi(2)).sqrt() <= reach
            });
        if double {
            self.controls.tap = None;
            let live = self
                .playback
                .session
                .as_ref()
                .is_some_and(|s| s.live);
            self.controls.overlay.idle = 0.0;
            if !live {
                let half = self.env.layout.w * 0.5;
                let step = if x < half { -10.0 } else { 30.0 };
                self.playback.player.seek(step);
            }
            return true;
        }
        self.controls.tap = Some((self.now, p.x, p.y));
        if self.controls.overlay.visible() {
            self.controls.overlay.hide();
        } else {
            let cx = self.player_context();
            self.controls.overlay.show(&cx);
        }
        true
    }

    pub(super) fn player_seek(&mut self, fraction: f32, released: bool) {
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

    pub(super) fn player_scroll(&mut self, p: Point, _dx: f32, dy: f32, touch: bool) {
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
}
