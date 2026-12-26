use glass_bench_core::input::Point;
use glass_bench_core::router::FieldGeom;
use glass_bench_core::text_field::TextField;

use super::surfaces::page_ref;
use super::{App, Page};
use crate::page::PageSurface;

impl App {
    pub fn text_entry_active(&self) -> bool {
        let top = self.top();
        top.field().is_some() && (top.is_flow() || !self.playback.is_active())
    }

    pub(super) fn field_ref(&self) -> Option<&TextField> {
        self.top().field()
    }

    pub(super) fn field_geom(&self) -> Option<FieldGeom> {
        self.top().hits().field_geom().cloned()
    }

    pub fn slot_rect(&self, row: usize, col: usize) -> Option<glass_bench_core::geom::Rect> {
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

    pub fn back_control_point(&self) -> Option<Point> {
        if !self.back_control_wanted() {
            return None;
        }
        let (x, y) = self.back_control_rect()?.center();
        Some(self.window_point(x, y))
    }

    pub fn settings_category_point(&self, index: usize) -> Option<Point> {
        let p = self.settings_view()?.category_point(index)?;
        Some(self.window_point(p.x, p.y))
    }

    pub fn slot_center(&self, row: usize, col: usize) -> Option<Point> {
        let r = self.top().hits().rect_of(row, col)?;
        let (x, y) = r.center();
        Some(self.window_point(x, y))
    }

    pub fn focused(&self) -> Option<(usize, usize)> {
        let f = match &self.screen {
            _ if self.details.last().is_some() => self.details.last()?.focus(),
            Page::Home(v) => crate::nav::Screen::grid(v.as_ref()).focus(),
            Page::Search(v) => v.phone_focus().unwrap_or_else(|| v.grid.focus()),
            Page::Settings(v) => v.active_grid().focus(),
            Page::Library(v) => crate::nav::Screen::grid(v.as_ref()).focus(),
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

    pub(crate) fn active_ref(&self) -> &dyn PageSurface {
        page_ref(&self.details, &self.screen)
    }

    pub fn flow_row_offset(&self) -> f32 {
        let top = self.top();
        if top.is_flow() {
            top.hits().row_offset()
        } else {
            0.0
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
}
