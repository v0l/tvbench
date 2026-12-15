use std::collections::HashMap;

use tv_core::focus::{FocusGrid, Key, RowSpec};

use super::{App, Page};
use crate::nav::Memo;
use crate::nav::{Destination, Region, Screen as NavScreen};
use crate::stage::Stage;
use crate::ui::{self, FocusAnim};
use crate::view_library::Library;
use glass_bench_core::router::{Hits, Target};

#[derive(Default)]
pub struct Shell {
    pub region: Option<Region>,
    pub menu_tab: usize,
    pub anim: FocusAnim,
    pub hits: Hits,
    pub memos: HashMap<Destination, Memo>,
    pub pending: Option<Memo>,
    pub banner: Option<tv_core::geom::Rect>,
    pub jump_from: Option<JumpOrigin>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpOrigin {
    SettingsRow(crate::view_settings::Pref),
    Home,
}

impl Shell {
    pub fn new() -> Shell {
        Shell {
            region: Some(Region::Content),
            menu_tab: Destination::Home.index(),
            ..Shell::default()
        }
    }
}

impl App {
    pub fn destination(&self) -> Destination {
        match &self.screen {
            Page::Home(_) => Destination::Home,
            Page::Search(_) => Destination::Search,
            Page::Settings(_) => Destination::Settings,
            Page::Live(_) => Destination::Live,
            Page::Library(v) => match v.lib {
                Library::Movies => Destination::Movies,
                Library::Shows => Destination::Shows,
                Library::All => Destination::Library,
            },
        }
    }

    pub fn region(&self) -> Region {
        if self.playback.is_active()
            || self.setup.is_some()
            || self.sources.is_some()
            || self.network_view.is_some()
            || !self.details.is_empty()
        {
            return Region::Overlay;
        }
        self.shell.region.unwrap_or(Region::Content)
    }

    pub fn menu_tab(&self) -> usize {
        self.shell.menu_tab
    }

    pub fn menu_center(&self, tab: usize) -> Option<tv_core::input::Point> {
        let r = self
            .shell
            .hits
            .tabs()
            .find(|(i, _)| *i == tab)
            .map(|(_, r)| r)?;
        let lay = self.env.layout;
        let (mut x, mut y) = r.center();
        if lay.overscan > 0.0 {
            let k = lay.content_scale();
            x = lay.w * 0.5 + (x - lay.w * 0.5) * k;
            y = lay.h * 0.5 + (y - lay.h * 0.5) * k;
        }
        Some(tv_core::input::Point {
            x: x * lay.scale,
            y: y * lay.scale,
        })
    }

    pub fn banner_rect(&self) -> Option<tv_core::geom::Rect> {
        self.shell.banner
    }

    pub fn menu_rect(&self) -> Option<tv_core::geom::Rect> {
        let mut it = self.shell.hits.tabs().map(|(_, r)| r);
        let first = it.next()?;
        Some(it.fold(first, |a, r| {
            let x = a.x.min(r.x);
            let y = a.y.min(r.y);
            let right = a.right().max(r.right());
            let bottom = a.bottom().max(r.bottom());
            tv_core::geom::Rect::new(x, y, right - x, bottom - y)
        }))
    }

    fn view_mut(&mut self) -> &mut dyn NavScreen {
        match &mut self.screen {
            Page::Home(v) => v.as_mut(),
            Page::Search(v) => v.as_mut(),
            Page::Settings(v) => v.as_mut(),
            Page::Library(v) => v.as_mut(),
            Page::Live(v) => v.as_mut(),
        }
    }

    pub(super) fn drop_pointer_focus(&mut self) {
        let gone = match self.input.device() {
            tv_core::input::Device::Touch => true,
            tv_core::input::Device::Pointer => !self.input.pointer_present(),
            _ => false,
        };
        if gone && self.shell.region == Some(Region::Content) {
            self.view_mut().show_focus(false);
        }
    }

    pub fn focus_menu(&mut self) {
        self.shell.region = Some(Region::Menu);
        self.shell.menu_tab = self.destination().index();
        self.view_mut().show_focus(false);
        self.menu_sync();
    }

    pub fn focus_content(&mut self) {
        self.shell.region = Some(Region::Content);
        let menu = FocusGrid::new(vec![RowSpec::bar(ui::TABS.len())]);
        self.shell.anim.blur(&menu);
        self.view_mut().show_focus(true);
    }

    pub(super) fn focus_menu_tab(&mut self, tab: usize) {
        self.shell.region = Some(Region::Menu);
        self.shell.menu_tab = tab;
        self.view_mut().show_focus(false);
        self.menu_sync();
    }

    pub fn menu_has_focus(&self) -> bool {
        self.region() == Region::Menu
    }

    pub fn menu_focus_amount(&self, tab: usize) -> f32 {
        self.shell.anim.amt(0, tab)
    }

    pub fn input_state(&self) -> String {
        format!(
            "region={:?} tab={} dest={:?} device={:?} anchor={} focus={:?} menu_amt={:.2} details={} saver={}",
            self.region(),
            self.shell.menu_tab,
            self.destination(),
            self.input.device(),
            self.hover_guard.keyboard_owns_focus(),
            self.focused(),
            self.menu_focus_amount(self.shell.menu_tab),
            self.details.len(),
            self.saver.is_some(),
        )
    }

    pub fn focus_trace(&self, width: f32, height: f32) -> String {
        let layout = crate::layout::Layout::new(width, height, 0);
        let keyboard = self.osk_focus();
        let cell = keyboard.or_else(|| self.focused());
        let fraction = cell
            .and_then(|(row, col)| self.slot_rect(row, col))
            .map(|r| r.center().1 / layout.h);
        format!(
            "focus screen={:?} details={} keyboard={} cell={:?} y_fraction={}",
            self.destination(),
            self.details.len(),
            keyboard.is_some(),
            cell,
            fraction.map_or("none".to_string(), |f| format!("{f:.3}")),
        )
    }

    pub fn menu_selected(&self) -> usize {
        self.destination().index()
    }

    pub fn content_focus(&self) -> Option<(usize, usize)> {
        self.focused()
    }

    fn menu_sync(&mut self) {
        let mut g = FocusGrid::new(vec![RowSpec::bar(ui::TABS.len())]);
        g.set_focus(0, self.shell.menu_tab);
        self.shell.anim.moved_to(g.focus());
        self.shell.anim.sync(&g, false);
    }

    pub(super) fn menu_key(&mut self, key: Key) {
        let n = ui::TABS.len();
        match key {
            Key::Left => {
                let tab = (self.shell.menu_tab + n - 1) % n;
                self.switch_tab(tab);
                self.focus_menu_tab(tab);
            }
            Key::Right => {
                let tab = (self.shell.menu_tab + 1) % n;
                self.switch_tab(tab);
                self.focus_menu_tab(tab);
            }
            Key::Select => {
                let tab = self.shell.menu_tab;
                if tab != self.destination().index() {
                    self.switch_tab(tab);
                }
            }
            Key::Down => self.focus_content(),
            _ => {}
        }
    }

    pub(super) fn return_from_jump(&mut self) -> bool {
        let Some(origin) = self.shell.jump_from.take() else {
            return false;
        };
        match origin {
            JumpOrigin::SettingsRow(pref) => {
                self.switch_tab(Destination::Settings.index());
                if let Page::Settings(s) = &mut self.screen {
                    s.goto(pref, &mut self.env);
                }
            }
            JumpOrigin::Home => self.switch_tab(Destination::Home.index()),
        }
        self.focus_content();
        true
    }

    pub(super) fn menu_back(&mut self) {
        if self.return_from_jump() {
            return;
        }
        if self.destination() != Destination::Home {
            self.switch_tab(Destination::Home.index());
            self.focus_menu();
        }
    }

    fn memo_of(&mut self) -> Memo {
        let reduced_choice = match &self.screen {
            Page::Library(v) => v.filter_choice(),
            _ => 0,
        };
        let f = match &self.screen {
            Page::Settings(v) => v.category_focus(),
            _ => self.view_mut().grid().focus(),
        };
        Memo {
            row: f.row,
            col: f.col,
            choice: reduced_choice,
        }
    }

    pub(super) fn remember_screen(&mut self) {
        if self.shell.pending.take().is_some() {
            return;
        }
        let d = self.destination();
        let m = self.memo_of();
        self.shell.memos.insert(d, m);
    }

    pub(super) fn restore_screen(&mut self) {
        let d = self.destination();
        let Some(m) = self.shell.memos.get(&d).copied() else {
            return;
        };
        match &mut self.screen {
            Page::Home(_) => {}
            Page::Live(_) => {}
            Page::Library(_) => self.shell.pending = Some(m),
            Page::Search(v) => {
                v.grid.set_focus(m.row, m.col);
                v.anim.sync(&v.grid, true);
            }
            Page::Settings(v) => v.focus_cell_at(m.row, m.col, &mut self.env),
        }
    }

    pub(super) fn apply_pending(&mut self) {
        let Some(m) = self.shell.pending else {
            return;
        };
        match &mut self.screen {
            Page::Library(v) if !v.loading => {
                v.choose_filter(m.choice);
                v.grid.set_focus(m.row, m.col);
                v.anim.sync(&v.grid, true);
                self.shell.pending = None;
            }
            Page::Library(_) => {}
            _ => self.shell.pending = None,
        }
    }

    pub(super) fn paint_menu(&mut self, st: &mut Stage, p: &mut glass_bench_render::Painter) {
        self.shell.hits.begin();
        self.shell.banner = None;
        let rects = ui::nav(st, p, &self.shell.anim, Some(0), self.destination().index());
        for (i, r) in rects.iter().enumerate() {
            self.shell.hits.tab(*r, i);
        }
        self.paint_network_banner(st, p);
        self.paint_activity_chip(st, p);
    }

    fn paint_activity_chip(&mut self, st: &mut Stage, p: &mut glass_bench_render::Painter) {
        let Some(text) = self.env.metadata_view.chip() else {
            return;
        };
        let lay = self.env.layout;
        let style = glass_bench_render::TextStyle::new(18.0, 600, ui::txt(0.8));
        let w = st.r.measure_text(text, &style).width + 32.0;
        let rect = tv_core::geom::Rect::new(lay.right() - w - 140.0, 40.0, w, 26.0);
        ui::glass(p, rect, 13.0, 0.3);
        p.text(
            rect.x + 16.0,
            rect.y + 1.0,
            text,
            style.width(w - 20.0).lines(1),
        );
    }

    fn paint_network_banner(&mut self, st: &mut Stage, p: &mut glass_bench_render::Painter) {
        let tv_core::network::NetworkStatus::Down(why) = self.env.network else {
            return;
        };
        if matches!(&self.screen, Page::Home(h) if h.empty) {
            return;
        }
        let lay = self.env.layout;
        let text = format!("No network. Waiting for it. {}", why.detail());
        let style = glass_bench_render::TextStyle::new(20.0, 600, ui::txt(0.95));
        let w = (st.r.measure_text(&text, &style).width + 40.0).min(lay.w - 192.0);
        let rect = tv_core::geom::Rect::new(96.0, 134.0, w, 28.0);
        self.shell.banner = Some(rect);
        ui::glass(p, rect, 14.0, 0.35);
        p.text(
            rect.x + 20.0,
            rect.y + 1.0,
            &text,
            style.width(w - 30.0).lines(1),
        );
    }

    pub(super) fn menu_hit(&self, x: f32, y: f32) -> Option<usize> {
        if !self.details.is_empty()
            || self.setup.is_some()
            || self.sources.is_some()
            || self.network_view.is_some()
        {
            return None;
        }
        match self.shell.hits.at(x, y) {
            Some(Target::Tab(i)) => Some(i),
            _ => None,
        }
    }
}
