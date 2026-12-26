use tv_core::media::MediaItem;
use tv_core::provider::RowRole;

use super::{CELL_GAP, CELL_MIN_W, Cell, Filter};
use crate::data::{HomeRow, RowState};
use crate::view_home::HomeView;

pub(super) struct Model {
    pub(super) cols: usize,
    pub(super) resume: Option<(usize, usize)>,
    pub(super) more_resume: Vec<(usize, usize)>,
    pub(super) grid: Vec<(usize, usize)>,
    pub(super) cells: Vec<Vec<Cell>>,
}

fn entries(rows: &[HomeRow], roles: &[RowRole], filter: Filter) -> Vec<(usize, usize)> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for role in roles {
        for (r, row) in rows.iter().enumerate() {
            let RowState::Ready(items) = &row.state else {
                continue;
            };
            if row.merged.role != *role {
                continue;
            }
            for (i, b) in items.iter().enumerate() {
                if filter.keeps(&b.item.kind) && !seen.contains(&b.item.id) {
                    seen.push(b.item.id.clone());
                    out.push((r, i));
                }
            }
        }
    }
    out
}

pub(super) fn item(rows: &[HomeRow], at: (usize, usize)) -> Option<&MediaItem> {
    match &rows.get(at.0)?.state {
        RowState::Ready(v) => v.get(at.1).map(|b| &b.item),
        _ => None,
    }
}

impl Model {
    pub(super) fn new(view: &HomeView, filter: Filter, all_resume: bool, width: f32) -> Model {
        let cols = ((width + CELL_GAP) / (CELL_MIN_W + CELL_GAP))
            .floor()
            .max(2.0) as usize;
        let mut resume = entries(
            &view.rows,
            &[RowRole::ContinueWatching, RowRole::NextUp],
            filter,
        );
        let first = (!resume.is_empty()).then(|| resume.remove(0));
        let grid = entries(&view.rows, &[RowRole::Latest, RowRole::Collection], filter);
        let mut cells = vec![
            vec![Cell::Search, Cell::Settings],
            Filter::ALL.map(Cell::Filter).to_vec(),
        ];
        if first.is_some() {
            if !resume.is_empty() {
                cells.push(vec![Cell::SeeAll]);
            }
            cells.push(vec![Cell::Details]);
            cells.push(vec![Cell::Resume]);
        }
        if all_resume {
            for line in resume.chunks(cols) {
                cells.push(line.iter().map(|&(r, i)| Cell::Item(r, i)).collect());
            }
        }
        if !view.empty {
            cells.push(vec![Cell::LibraryAll]);
            for line in grid.chunks(cols) {
                cells.push(line.iter().map(|&(r, i)| Cell::Item(r, i)).collect());
            }
        }
        let apps: Vec<Cell> = (0..view.apps.len()).map(Cell::App).collect();
        for line in apps.chunks(cols) {
            cells.push(line.to_vec());
        }
        Model {
            cols,
            resume: first,
            more_resume: if all_resume { resume } else { Vec::new() },
            grid,
            cells,
        }
    }

    pub(super) fn cell(&self, row: usize, col: usize) -> Option<Cell> {
        self.cells.get(row)?.get(col).copied()
    }

    pub(super) fn start(&self) -> (usize, usize) {
        let find = |want: fn(&Cell) -> bool| {
            self.cells
                .iter()
                .position(|r| r.first().is_some_and(want))
                .map(|r| (r, 0))
        };
        find(|c| *c == Cell::Resume)
            .or_else(|| find(|c| matches!(c, Cell::Item(..))))
            .unwrap_or((0, 0))
    }
}
