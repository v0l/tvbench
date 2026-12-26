use glass_bench_core::control::Control;
use glass_bench_core::geom::Rect;
use glass_bench_core::scroll::FocusVia;

use super::{App, Page};
use crate::overlay::Focus;

impl App {
    pub fn controls(&self) -> Vec<Control> {
        let mut out = if self.playback.is_active() && !self.panel_modal() {
            self.player_controls()
        } else {
            self.screen_controls()
        };
        for c in &mut out {
            c.rect = self.window_rect(c.rect);
        }
        out
    }

    pub fn shown_cells(&self) -> Vec<(usize, usize)> {
        let top = self.top();
        top.hits().shown_items().map(|(r, c, _)| (r, c)).collect()
    }

    pub fn player_stops(&self) -> Vec<Focus> {
        let hits = &self.player_hits;
        let open = self.controls.overlay.focus.menu();
        let rows = hits.menu.iter().filter_map(|(i, _)| Some((open?, *i)));
        let chips = (0..hits.chips.len()).filter(|_| open.is_none());
        chips
            .map(Focus::Bar)
            .chain(hits.knob.filter(|_| open.is_none()).map(|_| Focus::Seek))
            .chain(hits.tabs.iter().map(|(t, _)| Focus::Tabs(*t)))
            .chain(rows.map(|(m, i)| Focus::Menu(m, i)))
            .collect()
    }

    pub fn focus_slot(&mut self, row: usize, col: usize) {
        let (_, pending) = self.with_top(|layers| {
            if let Some(top) = layers.first_mut() {
                top.focus_at(row, col, FocusVia::Key);
            }
        });
        self.top().hits().follow_focus();
        self.finish(pending);
    }

    fn window_rect(&self, r: Rect) -> Rect {
        let from = self.window_point(r.x, r.y);
        let to = self.window_point(r.right(), r.bottom());
        Rect::new(from.x, from.y, to.x - from.x, to.y - from.y)
    }

    fn screen_controls(&self) -> Vec<Control> {
        let top = self.top();
        let mut out = Vec::new();
        if !top.is_flow() && self.details.is_empty() {
            let lit = self.menu_has_focus().then_some(self.menu_tab());
            out.extend(self.shell.hits.tabs().map(|(i, r)| {
                Control::new(crate::ui::TABS[i], r)
                    .group("menu")
                    .focused(lit == Some(i))
                    .active(i == self.menu_selected())
            }));
            if let Page::Settings(s) = &self.screen {
                out.extend(s.controls());
                return out;
            }
        }
        let lit = self.lit_slot();
        let active = self.active_slots();
        let cut = lit
            .filter(|at| !top.hits().shown_items().any(|(r, c, _)| (r, c) == *at))
            .and_then(|(r, c)| Some((r, c, top.hits().rect_of(r, c)?)));
        let cells = top.hits().shown_items().chain(cut);
        out.extend(cells.map(|(row, col, r)| {
            Control::new(format!("{row},{col}"), r)
                .group(format!("{:.0} high", r.h))
                .focused(lit == Some((row, col)))
                .active(active.contains(&(row, col)))
        }));
        out
    }

    fn lit_slot(&self) -> Option<(usize, usize)> {
        if self.source_ui().is_some_and(|u| u.phone_unlit()) {
            return None;
        }
        if !self.top().is_flow() {
            let unlit = match self.details.last() {
                Some(d) => d.phone_unlit(),
                None => match &self.screen {
                    Page::Home(v) => v.phone_unlit(),
                    Page::Library(v) => v.phone_unlit(),
                    Page::Search(v) => v.phone_unlit(),
                    _ => false,
                },
            };
            return self.focused().filter(|_| !self.menu_has_focus() && !unlit);
        }
        if let Some(cell) = self.osk_focus() {
            return Some(cell);
        }
        let at = self
            .setup_selected()
            .unwrap_or_else(|| self.panel_selected());
        let in_a_line = |(row, _, _): (usize, usize, Rect)| row == 0;
        let hits = self.top().hits();
        if hits.items().count() > 1 && hits.items().all(in_a_line) {
            return Some((0, at));
        }
        hits.items()
            .find(|(row, _, _)| *row == at)
            .map(|(row, col, _)| (row, col))
    }

    fn active_slots(&self) -> Vec<(usize, usize)> {
        if self.top().is_flow() || !self.details.is_empty() {
            return Vec::new();
        }
        match &self.screen {
            Page::Library(v) => {
                let mut slots = v.phone_solid().to_vec();
                slots.push((0, v.filter_index()));
                if v.phone_on() {
                    slots.push((1, v.sort_choice()));
                }
                slots
            }
            Page::Live(v) => vec![(0, v.selected_chip())],
            Page::Home(v) => v.phone_solid().to_vec(),
            _ => Vec::new(),
        }
    }

    fn player_controls(&self) -> Vec<Control> {
        let hits = &self.player_hits;
        let o = &self.controls.overlay;
        let loose = !o.skip_focused && !o.card_focused;
        let mut out = Vec::new();
        if let Some(r) = hits.skip {
            out.push(
                Control::new("Skip", r)
                    .group("skip")
                    .focused(o.skip_focused),
            );
        }
        if let Some(r) = hits.card {
            out.push(
                Control::new("Next", r)
                    .group("next")
                    .focused(o.card_focused),
            );
        }
        if let Some(r) = hits.knob {
            out.push(
                Control::new("Position", r)
                    .group("seek")
                    .focused(o.focus == Focus::Seek),
            );
        }
        for (i, (chip, r)) in hits.chips.iter().enumerate() {
            out.push(
                Control::new(format!("{chip:?}"), *r)
                    .group("chip")
                    .focused(loose && o.focus == Focus::Bar(i)),
            );
        }
        let open = o.focus.menu();
        for (tab, r) in &hits.tabs {
            out.push(
                Control::new(tab.tab_label(), *r)
                    .group("tab")
                    .focused(o.focus == Focus::Tabs(*tab))
                    .active(open == Some(*tab)),
            );
        }
        for (i, r) in &hits.menu {
            out.push(
                Control::new(format!("Menu row {i}"), *r)
                    .group("menu row")
                    .focused(open.is_some_and(|m| o.focus == Focus::Menu(m, *i))),
            );
        }
        out
    }
}
