use glass_bench_render::Painter;
use glass_bench_ui::Hint;
use tv_core::geom::Rect;
use tv_core::input::Device;

use super::{App, Page};
use crate::layout::Layout;
use crate::stage::Stage;
use crate::ui;

const HINT_SECS: f32 = 4.0;
const HINT_FADE_SECS: f32 = 0.5;

impl App {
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

    fn paint_scroll_bar(&self, p: &mut Painter) {
        let skin = ui::skin();
        let tokens = &skin.theme.list;
        let showing = self.scroll_age < tokens.bar_hold + tokens.bar_fade
            && self.setup.is_none()
            && self.sources.is_none()
            && self.network_view.is_none();
        if !showing {
            return;
        }
        if let Some((scroller, area)) = self.active_ref().scroll_bar(&self.env.layout) {
            let fade = glass_bench_ui::bar_fade(tokens, self.scroll_age);
            let axis = glass_bench_core::scroll::Axis::Vertical;
            glass_bench_ui::scroll_bar(p, &skin, area, axis, scroller, fade);
        }
    }

    fn paint_key_hints(&self, st: &mut Stage, p: &mut Painter, lay: &Layout) {
        let wanted = self.env.settings.key_hints
            && self.input.device() == Device::Keyboard
            && self.hint_age < HINT_SECS
            && !self.playback.is_active();
        if !wanted {
            return;
        }
        let fade = (1.0 - (self.hint_age - (HINT_SECS - HINT_FADE_SECS)).max(0.0) / HINT_FADE_SECS)
            .clamp(0.0, 1.0);
        let pairs = self.key_hints();
        let hints: Vec<Hint> = pairs
            .iter()
            .map(|(key, label)| Hint { key, label })
            .collect();
        let width = lay.col_w().min(lay.w - 160.0) + 160.0;
        let area = Rect::new((lay.w - width) * 0.5, 0.0, width, lay.h);
        let top = if lay.h > 1400.0 { 150.0 } else { lay.h - 92.0 };
        let skin = ui::skin();
        let layout = glass_bench_ui::hint_bar_layout(&mut st.r, &skin, &hints, area, top);
        glass_bench_ui::hint_bar(p, &skin, &hints, &layout, fade);
    }

    pub fn paint_input_overlays(&mut self, st: &mut Stage, p: &mut Painter, lay: &Layout) {
        self.paint_back_control(st, p, lay);
        self.paint_scroll_bar(p);
        self.paint_key_hints(st, p, lay);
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
