use crate::layout::PhoneScreen;
use crate::phone_page::PAD;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::Device;
use glass_bench_render::Painter;
use glass_bench_ui::Hint;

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
                || matches!(&self.screen, Page::Live(v) if v.panel.is_some())
                || matches!(&self.screen, Page::Settings(v) if v.inside_a_page()))
    }

    fn phone_page_screen(&self) -> Option<PhoneScreen> {
        if self.panel.is_some() {
            return None;
        }
        if let Some(p) = self.details.last() {
            return p.phone_screen();
        }
        if let Some(s) = self.source_ui() {
            return s.phone_screen();
        }
        if let Page::Library(v) = &self.screen
            && let Some(s) = v.phone_screen_facts()
        {
            return Some(s);
        }
        if let Page::Live(v) = &self.screen
            && let Some(s) = v.phone_screen_facts()
        {
            return Some(s);
        }
        None
    }

    pub fn back_control_wanted(&self) -> bool {
        ui::pointer_mode() && self.pushed_view_open()
    }

    pub fn back_control_rect(&self) -> Option<Rect> {
        self.back_hit
    }

    pub fn draw_input_overlays(&mut self, st: &mut Stage, p: &mut Painter, lay: &Layout) {
        let mut nav = glass_bench_core::nav::NavStack::new(());
        if self.back_control_wanted() {
            nav.push(());
        }
        let phone = self.phone_page_screen();
        let k = phone.map_or(1.0, |s| s.density / lay.scale);
        let (width_dp, height_dp) = (lay.w / k, lay.h / k);
        let scale = glass_bench_core::Scale {
            factor: 1.0,
            width_dp,
            height_dp,
        };
        let mut skin = ui::skin();
        let text = if phone.is_some() { 14.0 } else { 24.0 };
        skin.theme.type_scale.button = text;
        skin.theme.spacing.button_pad = 24.0;
        let (x, y) = match phone {
            Some(s) => (s.safe[0] + PAD, s.safe[1]),
            None => (lay.left().min(lay.w * 0.05), 4.0),
        };
        let pill = glass_bench_ui::back_pill_for(&nav, &mut st.r, &skin, &scale, x, y);
        if let Some(l) = &pill {
            p.push_scale_about(0.0, 0.0, k);
            glass_bench_ui::back_pill(p, &skin, l, 0.0);
            p.pop_transform();
        }
        self.back_hit = pill.map(|l| Rect::new(l.hit.x * k, l.hit.y * k, l.hit.w * k, l.hit.h * k));

        let skin = ui::skin();
        let tokens = &skin.theme.list;
        let bar_showing = self.scroll_age < tokens.bar_hold + tokens.bar_fade
            && self.setup.is_none()
            && self.sources.is_none()
            && self.network_view.is_none();
        if bar_showing
            && let Some((scroller, area)) = self.active_ref().scroll_bar(&self.env.layout)
        {
            let fade = glass_bench_ui::bar_fade(tokens, self.scroll_age);
            let axis = glass_bench_core::scroll::Axis::Vertical;
            glass_bench_ui::scroll_bar(p, &skin, area, axis, scroller, fade);
        }

        let hints_wanted = self.env.settings.key_hints
            && !self.on_phone()
            && self.input.device() == Device::Keyboard
            && self.hint_age < HINT_SECS
            && !self.playback.is_active();
        if hints_wanted {
            let fade = (1.0
                - (self.hint_age - (HINT_SECS - HINT_FADE_SECS)).max(0.0) / HINT_FADE_SECS)
                .clamp(0.0, 1.0);
            let pairs = self.key_hints();
            let hints: Vec<Hint> = pairs
                .iter()
                .map(|(key, label)| Hint { key, label })
                .collect();
            let width = lay.col_w().min(lay.w - 160.0) + 160.0;
            let area = Rect::new((lay.w - width) * 0.5, 0.0, width, lay.h);
            let top = if lay.h > 1400.0 { 150.0 } else { lay.h - 92.0 };
            let layout = glass_bench_ui::hint_bar_layout(&mut st.r, &skin, &hints, area, top);
            glass_bench_ui::hint_bar(p, &skin, &hints, &layout, fade);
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
