mod model;
mod page;
mod view;

use glass_bench_widgets::Id;
use tv_core::media::MediaKind;

use self::model::Model;
use super::HomeView;
use crate::layout::PhoneScreen;
use crate::nav::Destination;
use crate::phone_page::{PhoneCell, PhonePage};

const CELL_GAP: f32 = 10.0;
const CELL_MIN_W: f32 = 104.0;
const POSTER_ASPECT: f32 = 1.5;
const POSTER_GAP: f32 = 10.0;
const RESUME_H: f32 = 210.0;
const LINK_W: f32 = 72.0;
const SETTINGS_W: f32 = 92.0;
const CHIP_W: [f32; 4] = [56.0, 86.0, 82.0, 66.0];
const CHIP_GAP: f32 = 8.0;
const TITLE_W: f32 = 96.0;
const ONE_ROW_W: f32 = 600.0;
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

impl PhoneCell for Cell {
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
    pub(super) page: PhonePage<Cell>,
    solid: Vec<(usize, usize)>,
}

impl crate::phone_page::HasScreen for Phone {
    fn screen_mut(&mut self) -> &mut PhoneScreen {
        &mut self.page.screen
    }
}

impl Phone {
    pub(super) fn new(screen: PhoneScreen) -> Phone {
        Phone {
            filter: Filter::All,
            all_resume: false,
            page: PhonePage::new(screen),
            solid: Vec::new(),
        }
    }

    pub(super) fn step(&mut self, dt: f32) {
        self.page.step(dt);
    }

    fn sync(&mut self, view: &HomeView) -> Model {
        let model = Model::new(view, self.filter, self.all_resume, self.page.inner_w());
        self.page.sync(model.cells.clone(), model.start());
        model
    }

    fn choose(&mut self, filter: Filter) {
        self.filter = filter;
        self.all_resume = false;
        self.page.to_top();
    }
}
