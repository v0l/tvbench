mod model;
mod page;
mod view;

use glass_bench_core::focus::{FocusGrid, RowSpec};
use glass_bench_core::geom::Rect;
use glass_bench_core::scroll::{ScrollSnapshot, Scroller};
use glass_bench_ui::{Fx, Look, Skin, Stack, Surface, SurfaceStyle, Tone};
use glass_bench_widgets::Id;
use tv_core::media::MediaKind;

use self::model::Model;
use super::HomeView;
use crate::layout::PhoneScreen;
use crate::nav::Destination;
use crate::pane::Pane;
use crate::ui;

const PAD: f32 = 16.0;
const CELL_GAP: f32 = 10.0;
const CELL_MIN_W: f32 = 104.0;
const POSTER_ASPECT: f32 = 1.5;
const POSTER_GAP: f32 = 10.0;
const RESUME_H: f32 = 210.0;
const TOUCH: f32 = 48.0;
const LINK_W: f32 = 72.0;
const SETTINGS_W: f32 = 92.0;
const CHIP_W: [f32; 4] = [56.0, 86.0, 82.0, 66.0];
const CHIP_GAP: f32 = 8.0;
const TITLE_W: f32 = 96.0;
const ONE_ROW_W: f32 = 600.0;
const CARD_RADIUS: f32 = 14.0;
const TALL: f32 = 1_000_000.0;
const PAGE: Id = Id::new("phone-page");
const RESUME_ART: Id = Id::new("phone-resume-art");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Movies,
    Shows,
    Live,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Movies, Filter::Shows, Filter::Live];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Movies => "Movies",
            Filter::Shows => "Shows",
            Filter::Live => "Live",
        }
    }

    fn keeps(self, kind: &MediaKind) -> bool {
        match self {
            Filter::All => true,
            Filter::Movies => *kind == MediaKind::Movie,
            Filter::Shows => matches!(
                kind,
                MediaKind::Show | MediaKind::Season | MediaKind::Episode | MediaKind::Anime
            ),
            Filter::Live => false,
        }
    }

    fn library(self) -> Destination {
        match self {
            Filter::Movies => Destination::Movies,
            Filter::Shows => Destination::Shows,
            Filter::Live => Destination::Live,
            Filter::All => Destination::Library,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Settings,
    Filter(Filter),
    SeeAll,
    Resume,
    Details,
    LibraryAll,
    Item(usize, usize),
    App(usize),
    Search,
}

impl Cell {
    fn id(self) -> Id {
        match self {
            Cell::Settings => Id::new("phone-settings"),
            Cell::Filter(f) => Id::new("phone-filter").index(f as u32),
            Cell::SeeAll => Id::new("phone-see-all"),
            Cell::Resume => Id::new("phone-resume"),
            Cell::Details => RESUME_ART,
            Cell::LibraryAll => Id::new("phone-library"),
            Cell::Item(r, i) => Id::new("phone-item").index(r as u32).index(i as u32),
            Cell::App(i) => Id::new("phone-app").index(i as u32),
            Cell::Search => Id::new("phone-search"),
        }
    }
}

pub struct Phone {
    pub filter: Filter,
    all_resume: bool,
    pub(super) grid: FocusGrid,
    pub(super) scroll: Scroller,
    pub(super) screen: PhoneScreen,
    lens: Vec<usize>,
    targets: Vec<(Cell, Rect)>,
    solid: Vec<(usize, usize)>,
    reveal: Option<tv_core::scroll::ScrollSpec>,
    lit: bool,
    pane: Pane,
}

impl Phone {
    pub(super) fn new(screen: PhoneScreen) -> Phone {
        Phone {
            filter: Filter::All,
            all_resume: false,
            grid: FocusGrid::new(vec![RowSpec::strip(1)]),
            scroll: crate::ui::scroller(),
            screen,
            lens: Vec::new(),
            targets: Vec::new(),
            solid: Vec::new(),
            reveal: None,
            lit: false,
            pane: Pane::new(),
        }
    }

    pub(super) fn step(&mut self, dt: f32) {
        self.scroll.step(dt);
        self.pane.step(dt);
    }

    fn inner_w(&self) -> f32 {
        let s = &self.screen;
        (s.width - s.safe[0] - s.safe[2] - PAD * 2.0).max(CELL_MIN_W)
    }

    fn sync(&mut self, view: &HomeView) -> Model {
        let model = Model::new(view, self.filter, self.all_resume, self.inner_w());
        let lens: Vec<usize> = model.cells.iter().map(Vec::len).collect();
        if lens != self.lens {
            let old = (!self.lens.is_empty()).then(|| self.grid.focus());
            self.grid = FocusGrid::new(lens.iter().map(|&n| RowSpec::strip(n)).collect());
            let (row, col) = match old {
                Some(f) if f.row < lens.len() => (f.row, f.col),
                _ => model.start(),
            };
            self.grid.set_focus(row, col);
            self.lens = lens;
        }
        model
    }

    fn follow(&mut self, cell: Cell) {
        let Some(spec) = self.reveal else {
            return;
        };
        let r = self.pane.ui.responses.get(cell.id()).rect;
        self.scroll.set_extent(spec.extent(), spec.view_height);
        self.scroll
            .scroll_to(tv_core::scroll::scroll_target(&spec, r.y, r.h));
    }

    fn choose(&mut self, filter: Filter) {
        self.filter = filter;
        self.all_resume = false;
        self.scroll.restore(ScrollSnapshot { offset: 0.0 });
    }
}

fn pill_fill(a: f32) -> Stack {
    Stack::new().with(Fx::Fill {
        tone: Tone::Paper,
        a,
    })
}

fn focused_style() -> SurfaceStyle {
    SurfaceStyle::new(pill_fill(0.22).with(Fx::Border {
        tone: Tone::Paper,
        w: 3.0,
        a: 1.0,
        grow: 3.0,
    }))
}

fn look() -> Look {
    let mut look = ui::look();
    look.theme.type_scale.button = 14.0;
    look.set(
        Surface::Pill,
        SurfaceStyle::new(pill_fill(0.09)).active(pill_fill(0.95)),
    );
    look
}

fn card_skin() -> Skin {
    let mut s = ui::skin();
    let c = &mut s.theme.card;
    c.chip_size = 10.0;
    c.chip_height = 20.0;
    c.chip_pad = 6.0;
    c.chip_inset = 7.0;
    c.chip_text_dy = 3.0;
    c.progress_inset = 8.0;
    c.progress_bottom = 8.0;
    c.progress_height = 4.0;
    c.progress_fade_height = 32.0;
    c.rest_shadow_blur = 8.0;
    c.rest_shadow_dy = 3.0;
    c.edge_ring_width = 2.0;
    s
}
