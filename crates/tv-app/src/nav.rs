use tv_core::focus::{FocusGrid, Key};

use crate::app::Env;
use crate::view_home::Outcome;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Destination {
    Search,
    Home,
    Movies,
    Shows,
    Library,
    Live,
    Settings,
}

impl Destination {
    pub const ALL: [Destination; 7] = [
        Destination::Search,
        Destination::Home,
        Destination::Movies,
        Destination::Shows,
        Destination::Library,
        Destination::Live,
        Destination::Settings,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|d| *d == self).unwrap_or(1)
    }

    pub fn from_index(i: usize) -> Destination {
        Self::ALL.get(i).copied().unwrap_or(Destination::Home)
    }

    pub fn label(self) -> &'static str {
        crate::ui::TABS[self.index()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Destination::Search => "search",
            Destination::Home => "home",
            Destination::Movies => "movies",
            Destination::Shows => "shows",
            Destination::Library => "library",
            Destination::Live => "live",
            Destination::Settings => "settings",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pushed {
    Details,
    Player,
    Setup,
    Sources,
}

pub const PUSHED: [Pushed; 4] = [
    Pushed::Details,
    Pushed::Player,
    Pushed::Setup,
    Pushed::Sources,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Menu,
    Content,
    Overlay,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Memo {
    pub row: usize,
    pub col: usize,
    pub choice: usize,
}

pub trait Screen {
    fn grid(&self) -> &FocusGrid;
    fn press(&mut self, key: Key, env: &mut Env) -> Outcome;
    fn on_enter(&mut self) {}
    fn on_leave(&mut self) {}
    fn top_level(&self) -> bool {
        true
    }
    fn show_focus(&mut self, on: bool);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_match_the_menu_labels() {
        for (i, d) in Destination::ALL.iter().enumerate() {
            assert_eq!(d.index(), i);
            assert_eq!(Destination::from_index(i), *d);
            assert_eq!(d.label(), crate::ui::TABS[i]);
        }
        assert_eq!(Destination::ALL.len(), crate::ui::TABS.len());
    }
}
