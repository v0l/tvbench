use glass_bench_core::focus::Key;

pub const SKIP_BACK_SECS: f64 = 10.0;
pub const SKIP_FORWARD_SECS: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    PlayPause,
    Previous,
    Next,
    Back10,
    Forward30,
    Volume,
    Audio,
    Subtitles,
    Quality,
    Speed,
    Aspect,
    Info,
}

impl Chip {
    pub const ALL: [Chip; 12] = [
        Chip::Previous,
        Chip::Back10,
        Chip::PlayPause,
        Chip::Forward30,
        Chip::Next,
        Chip::Volume,
        Chip::Audio,
        Chip::Subtitles,
        Chip::Quality,
        Chip::Speed,
        Chip::Aspect,
        Chip::Info,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

pub fn flow(widths: &[f32], max_w: f32, gap: f32, pitch: f32) -> (Vec<Slot>, usize) {
    let mut out = Vec::with_capacity(widths.len());
    let (mut x, mut row) = (0.0f32, 0usize);
    for &w in widths {
        let w = w.min(max_w);
        if x > 0.0 && x + w > max_w {
            x = 0.0;
            row += 1;
        }
        out.push(Slot {
            x,
            y: row as f32 * pitch,
            w,
        });
        x += w + gap;
    }
    (out, row + 1)
}

pub fn step_scrub(position: f64, duration: f64, held_secs: f64, dir: f64) -> f64 {
    let rate = if held_secs < 0.6 {
        10.0
    } else if held_secs < 1.8 {
        30.0
    } else if held_secs < 3.6 {
        60.0
    } else {
        120.0
    };
    (position + dir * rate).clamp(0.0, duration.max(0.0))
}

pub fn chapter_index(chapters: &[f64], position: f64) -> Option<usize> {
    chapters.iter().rposition(|c| *c <= position + 0.001)
}

pub fn jump_chapter(chapters: &[f64], position: f64, dir: i32) -> Option<f64> {
    if chapters.is_empty() {
        return None;
    }
    let at = chapter_index(chapters, position);
    if dir > 0 {
        chapters.get(at.map(|i| i + 1).unwrap_or(0)).copied()
    } else {
        match at {
            Some(i) if position - chapters[i] > 3.0 => Some(chapters[i]),
            Some(i) if i > 0 => Some(chapters[i - 1]),
            _ => Some(0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Audio,
    Subtitles,
    Quality,
    Speed,
    Aspect,
    Chapters,
    Info,
    Stats,
    Programme,
}

impl Menu {
    pub fn is_info_tab(self) -> bool {
        matches!(self, Menu::Programme | Menu::Chapters | Menu::Stats)
    }

    pub fn tab_label(self) -> &'static str {
        match self {
            Menu::Programme => "Programme",
            Menu::Chapters => "Chapters",
            _ => "Playback",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Focus {
    Hidden,
    Bar(usize),
    Seek,
    Menu(Menu, usize),
    Tabs(Menu),
}

impl Focus {
    pub fn menu(&self) -> Option<Menu> {
        match self {
            Focus::Menu(m, _) | Focus::Tabs(m) => Some(*m),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    None,
    TogglePause,
    SeekBy(f64),
    SeekTo(f64),
    Previous,
    NextEpisode,
    VolumeStep(i32),
    ToggleMute,
    OpenMenu(Menu),
    Pick(Menu, usize),
    Skip,
    CancelNext,
    ChapterJump(i32),
    Stop,
}

#[derive(Clone, Debug)]
pub struct Overlay {
    pub focus: Focus,
    pub idle: f32,
    pub hide_after: f32,
    pub scrub: Option<f64>,
    pub held: f64,
    pub last_dir: f64,
    pub skip_focused: bool,
    pub card_focused: bool,
}

pub struct Context {
    pub duration: f64,
    pub position: f64,
    pub menu_len: usize,
    pub skip_offered: bool,
    pub card_offered: bool,
    pub paused: bool,
    pub has_next: bool,
    pub has_prev: bool,
    pub chips: Vec<Chip>,
    pub info_tabs: Vec<Menu>,
}

impl Overlay {
    pub fn new(hide_after: f32) -> Overlay {
        Overlay {
            focus: Focus::Hidden,
            idle: 0.0,
            hide_after,
            scrub: None,
            held: 0.0,
            last_dir: 0.0,
            skip_focused: false,
            card_focused: false,
        }
    }

    pub fn visible(&self) -> bool {
        self.focus != Focus::Hidden
    }

    pub fn hide(&mut self) {
        self.focus = Focus::Hidden;
        self.scrub = None;
        self.held = 0.0;
        self.skip_focused = false;
        self.card_focused = false;
    }

    pub fn show(&mut self, cx: &Context) {
        self.idle = 0.0;
        if self.focus == Focus::Hidden {
            self.focus = Focus::Bar(self.default_chip(cx));
        }
    }

    pub fn step(&mut self, dt: f32, paused: bool) {
        if self.focus.menu().is_some() || paused || self.scrub.is_some() {
            self.idle = 0.0;
            return;
        }
        if self.focus == Focus::Hidden {
            return;
        }
        self.idle += dt;
        if self.idle >= self.hide_after {
            self.focus = Focus::Hidden;
            self.scrub = None;
            self.held = 0.0;
        }
    }

    pub fn commit_scrub(&mut self) -> Option<f64> {
        self.held = 0.0;
        self.last_dir = 0.0;
        self.scrub.take()
    }

    pub fn back(&mut self, cx: &Context) -> Action {
        self.idle = 0.0;
        if cx.card_offered {
            self.card_focused = false;
            return Action::CancelNext;
        }
        if cx.skip_offered && self.skip_focused {
            self.skip_focused = false;
            return Action::None;
        }
        match self.focus.clone() {
            Focus::Hidden => return Action::Stop,
            Focus::Seek => {
                self.commit_scrub();
                self.focus = Focus::Hidden;
            }
            Focus::Bar(_) | Focus::Tabs(_) | Focus::Menu(..) => self.focus = Focus::Hidden,
        }
        Action::None
    }

    pub fn press(&mut self, key: Key, cx: &Context) -> Action {
        self.idle = 0.0;
        if cx.card_offered && self.card_focused {
            return match key {
                Key::Select => Action::NextEpisode,
                Key::Up | Key::Down => {
                    self.card_focused = false;
                    Action::None
                }
                _ => Action::None,
            };
        }
        if cx.skip_offered && self.skip_focused {
            return match key {
                Key::Select => {
                    self.skip_focused = false;
                    Action::Skip
                }
                _ => {
                    self.skip_focused = false;
                    Action::None
                }
            };
        }
        match self.focus.clone() {
            Focus::Hidden => match key {
                Key::Select if cx.card_offered => {
                    self.card_focused = true;
                    self.focus = Focus::Bar(self.default_chip(cx));
                    Action::None
                }
                Key::Select if cx.skip_offered => {
                    self.skip_focused = true;
                    self.focus = Focus::Bar(self.default_chip(cx));
                    Action::None
                }
                Key::Select => {
                    self.focus = Focus::Bar(self.default_chip(cx));
                    Action::TogglePause
                }
                Key::Left | Key::Right => {
                    self.focus = Focus::Seek;
                    self.arrow(key, cx)
                }
                _ => {
                    self.focus = Focus::Bar(self.default_chip(cx));
                    Action::None
                }
            },
            Focus::Seek => match key {
                Key::Left | Key::Right => self.arrow(key, cx),
                Key::Down => {
                    self.commit_scrub();
                    self.focus = Focus::Bar(self.default_chip(cx));
                    Action::None
                }
                Key::Up => {
                    if cx.skip_offered {
                        self.skip_focused = true;
                    }
                    Action::None
                }
                _ => match self.commit_scrub() {
                    Some(t) => Action::SeekTo(t),
                    None => Action::TogglePause,
                },
            },
            Focus::Bar(i) => {
                let n = cx.chips.len().max(1);
                match key {
                    Key::Left => {
                        self.focus = Focus::Bar((i + n - 1) % n);
                        Action::None
                    }
                    Key::Right => {
                        self.focus = Focus::Bar((i + 1) % n);
                        Action::None
                    }
                    Key::Up => {
                        self.focus = Focus::Seek;
                        Action::None
                    }
                    Key::Down => {
                        if cx.skip_offered {
                            self.skip_focused = true;
                        }
                        Action::None
                    }
                    _ => self.activate(cx.chips.get(i).copied(), cx),
                }
            }
            Focus::Tabs(m) => match key {
                Key::Left | Key::Right => {
                    self.focus = Focus::Tabs(self.next_tab(m, key, cx));
                    Action::None
                }
                Key::Down | Key::Select => {
                    self.focus = Focus::Menu(m, 0);
                    Action::None
                }
                _ => Action::None,
            },
            Focus::Menu(m, i) => {
                let n = cx.menu_len.max(1);
                let tabbed = m.is_info_tab() && cx.info_tabs.len() > 1 && cx.info_tabs.contains(&m);
                match key {
                    Key::Up if tabbed && i == 0 => {
                        self.focus = Focus::Tabs(m);
                        Action::None
                    }
                    Key::Up => {
                        self.focus = Focus::Menu(m, (i + n - 1) % n);
                        Action::None
                    }
                    Key::Down => {
                        self.focus = Focus::Menu(m, (i + 1) % n);
                        Action::None
                    }
                    Key::Left | Key::Right if m == Menu::Chapters => {
                        let dir = if key == Key::Left { -1 } else { 1 };
                        Action::ChapterJump(dir)
                    }
                    Key::Left | Key::Right if tabbed => {
                        self.focus = Focus::Menu(self.next_tab(m, key, cx), 0);
                        Action::None
                    }
                    Key::Left | Key::Right => Action::None,
                    Key::Select if m == Menu::Programme => {
                        let back = self.chip_for(m, cx);
                        self.focus = Focus::Bar(back);
                        Action::None
                    }
                    _ => Action::Pick(m, i),
                }
            }
        }
    }

    pub fn focus_chip_index(&self, cx: &Context, chip: Chip) -> Option<usize> {
        cx.chips.iter().position(|c| *c == chip)
    }

    fn next_tab(&self, m: Menu, key: Key, cx: &Context) -> Menu {
        let tabs = &cx.info_tabs;
        let Some(at) = tabs.iter().position(|t| *t == m) else {
            return m;
        };
        let n = tabs.len();
        let to = if key == Key::Left {
            (at + n - 1) % n
        } else {
            (at + 1) % n
        };
        tabs[to]
    }

    fn default_chip(&self, cx: &Context) -> usize {
        cx.chips
            .iter()
            .position(|c| *c == Chip::PlayPause)
            .unwrap_or(0)
    }

    fn chip_for(&self, m: Menu, cx: &Context) -> usize {
        let want = match m {
            Menu::Audio => Chip::Audio,
            Menu::Subtitles => Chip::Subtitles,
            Menu::Quality => Chip::Quality,
            Menu::Speed => Chip::Speed,
            Menu::Aspect => Chip::Aspect,
            Menu::Chapters | Menu::Info | Menu::Programme | Menu::Stats => Chip::Info,
        };
        cx.chips
            .iter()
            .position(|c| *c == want)
            .unwrap_or_else(|| self.default_chip(cx))
    }

    fn arrow(&mut self, key: Key, cx: &Context) -> Action {
        if cx.duration <= 0.0 {
            return Action::None;
        }
        let dir = if key == Key::Left { -1.0 } else { 1.0 };
        if dir == self.last_dir {
            self.held += 0.12;
        } else {
            self.held = 0.0;
        }
        self.last_dir = dir;
        let base = self.scrub.unwrap_or(cx.position);
        let next = step_scrub(base, cx.duration, self.held, dir);
        self.scrub = Some(next);
        Action::None
    }

    fn activate(&mut self, chip: Option<Chip>, cx: &Context) -> Action {
        let open = |s: &mut Overlay, m: Menu| {
            s.focus = Focus::Menu(m, 0);
            Action::OpenMenu(m)
        };
        match chip {
            None => Action::None,
            Some(Chip::PlayPause) => Action::TogglePause,
            Some(Chip::Previous) => {
                if cx.has_prev {
                    Action::Previous
                } else {
                    Action::SeekTo(0.0)
                }
            }
            Some(Chip::Next) => {
                if cx.has_next {
                    Action::NextEpisode
                } else {
                    Action::None
                }
            }
            Some(Chip::Back10) => Action::SeekBy(-SKIP_BACK_SECS),
            Some(Chip::Forward30) => Action::SeekBy(SKIP_FORWARD_SECS),
            Some(Chip::Volume) => Action::ToggleMute,
            Some(Chip::Audio) => open(self, Menu::Audio),
            Some(Chip::Subtitles) => open(self, Menu::Subtitles),
            Some(Chip::Quality) => open(self, Menu::Quality),
            Some(Chip::Speed) => open(self, Menu::Speed),
            Some(Chip::Aspect) => open(self, Menu::Aspect),
            Some(Chip::Info) => open(self, Menu::Info),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx() -> Context {
        Context {
            duration: 3600.0,
            position: 600.0,
            menu_len: 3,
            skip_offered: false,
            card_offered: false,
            paused: false,
            has_next: true,
            has_prev: true,
            chips: Chip::ALL.to_vec(),
            info_tabs: vec![Menu::Chapters, Menu::Stats],
        }
    }

    #[test]
    fn the_info_tabs_switch_with_left_and_right_and_back_hides_the_controls() {
        let mut o = Overlay::new(5.0);
        let mut c = cx();
        c.info_tabs = vec![Menu::Programme, Menu::Stats];
        o.focus = Focus::Menu(Menu::Programme, 0);
        o.press(Key::Right, &c);
        assert_eq!(o.focus, Focus::Menu(Menu::Stats, 0));
        o.press(Key::Right, &c);
        assert_eq!(o.focus, Focus::Menu(Menu::Programme, 0));
        o.press(Key::Up, &c);
        assert_eq!(o.focus, Focus::Tabs(Menu::Programme));
        o.press(Key::Left, &c);
        assert_eq!(o.focus, Focus::Tabs(Menu::Stats));
        o.press(Key::Down, &c);
        assert_eq!(o.focus, Focus::Menu(Menu::Stats, 0));
        o.back(&c);
        assert_eq!(o.focus, Focus::Hidden);
    }

    #[test]
    fn chapters_keep_left_and_right_for_jumps_and_reach_the_tabs_with_up() {
        let mut o = Overlay::new(5.0);
        let c = cx();
        o.focus = Focus::Menu(Menu::Chapters, 0);
        assert_eq!(o.press(Key::Right, &c), Action::ChapterJump(1));
        o.press(Key::Up, &c);
        assert_eq!(o.focus, Focus::Tabs(Menu::Chapters));
        o.press(Key::Right, &c);
        assert_eq!(o.focus, Focus::Tabs(Menu::Stats));
        o.press(Key::Select, &c);
        assert_eq!(o.focus, Focus::Menu(Menu::Stats, 0));
    }

    #[test]
    fn chips_stay_in_one_row_when_they_fit() {
        let (slots, rows) = flow(&[100.0, 100.0, 100.0], 400.0, 10.0, 90.0);
        assert_eq!(rows, 1);
        assert_eq!(slots[1].x, 110.0);
        assert!(slots.iter().all(|s| s.y == 0.0));
    }

    #[test]
    fn chips_wrap_to_a_new_row_instead_of_leaving_the_bar() {
        let (slots, rows) = flow(&[200.0, 200.0, 200.0], 500.0, 10.0, 90.0);
        assert_eq!(rows, 2);
        assert_eq!(slots[2].x, 0.0);
        assert_eq!(slots[2].y, 90.0);
        assert!(slots.iter().all(|s| s.x + s.w <= 500.0));
    }

    #[test]
    fn a_chip_wider_than_the_bar_is_clamped_not_dropped() {
        let (slots, rows) = flow(&[900.0, 100.0], 500.0, 10.0, 90.0);
        assert_eq!(slots[0].w, 500.0);
        assert_eq!(rows, 2);
        assert_eq!(slots.len(), 2);
    }

    #[test]
    fn any_key_shows_the_bar_and_select_pauses_while_showing() {
        let mut o = Overlay::new(5.0);
        assert!(!o.visible());
        assert_eq!(o.press(Key::Up, &cx()), Action::None);
        assert!(o.visible());
        let mut o = Overlay::new(5.0);
        assert_eq!(o.press(Key::Select, &cx()), Action::TogglePause);
        assert!(o.visible());
    }

    #[test]
    fn back_walks_menu_then_bar_then_stops_playback() {
        let mut o = Overlay::new(5.0);
        let c = cx();
        o.press(Key::Up, &c);
        let audio = c.chips.iter().position(|x| *x == Chip::Audio).unwrap();
        o.focus = Focus::Bar(audio);
        assert_eq!(o.press(Key::Select, &c), Action::OpenMenu(Menu::Audio));
        assert!(matches!(o.focus, Focus::Menu(Menu::Audio, 0)));
        assert_eq!(o.back(&c), Action::None);
        assert_eq!(o.focus, Focus::Hidden);
        assert_eq!(o.back(&c), Action::Stop);
    }

    #[test]
    fn the_bar_hides_after_the_idle_delay_and_never_while_paused_or_in_a_menu() {
        let mut o = Overlay::new(4.0);
        let c = cx();
        o.press(Key::Up, &c);
        o.step(3.9, false);
        assert!(o.visible());
        o.step(0.2, false);
        assert!(!o.visible());
        o.press(Key::Up, &c);
        o.step(60.0, true);
        assert!(o.visible());
        o.focus = Focus::Menu(Menu::Quality, 0);
        o.step(60.0, false);
        assert!(o.visible());
    }

    #[test]
    fn a_key_press_restarts_the_idle_timer() {
        let mut o = Overlay::new(4.0);
        let c = cx();
        o.press(Key::Up, &c);
        o.step(3.0, false);
        o.press(Key::Left, &c);
        o.step(3.0, false);
        assert!(o.visible());
    }

    #[test]
    fn left_and_right_scrub_then_select_commits_one_seek() {
        let mut o = Overlay::new(5.0);
        let c = cx();
        assert_eq!(o.press(Key::Right, &c), Action::None);
        assert_eq!(o.scrub, Some(610.0));
        o.press(Key::Right, &c);
        assert_eq!(o.scrub, Some(620.0));
        assert_eq!(o.press(Key::Select, &c), Action::SeekTo(620.0));
        assert_eq!(o.scrub, None);
    }

    #[test]
    fn holding_a_direction_speeds_the_scrub_up_and_a_reversal_resets_it() {
        let mut o = Overlay::new(5.0);
        let c = cx();
        for _ in 0..4 {
            o.press(Key::Right, &c);
        }
        let slow = o.scrub.unwrap();
        for _ in 0..30 {
            o.press(Key::Right, &c);
        }
        assert!(o.scrub.unwrap() - slow > 30.0 * 10.0);
        o.press(Key::Left, &c);
        let after = o.scrub.unwrap();
        assert!((after - (o.scrub.unwrap())).abs() < f64::EPSILON);
        assert!(o.held < 0.1);
    }

    #[test]
    fn scrubbing_stops_at_both_ends() {
        assert_eq!(step_scrub(5.0, 100.0, 0.0, -1.0), 0.0);
        assert_eq!(step_scrub(95.0, 100.0, 0.0, 1.0), 100.0);
        assert_eq!(step_scrub(5.0, 0.0, 0.0, 1.0), 0.0);
    }

    #[test]
    fn left_and_right_move_along_the_bar_and_wrap() {
        let mut o = Overlay::new(5.0);
        let c = cx();
        o.focus = Focus::Bar(0);
        o.press(Key::Left, &c);
        assert_eq!(o.focus, Focus::Bar(c.chips.len() - 1));
        o.press(Key::Right, &c);
        assert_eq!(o.focus, Focus::Bar(0));
    }

    #[test]
    fn up_and_down_move_between_the_bar_and_the_seek_bar() {
        let mut o = Overlay::new(5.0);
        let c = cx();
        o.focus = Focus::Bar(2);
        o.press(Key::Up, &c);
        assert_eq!(o.focus, Focus::Seek);
        o.press(Key::Down, &c);
        assert!(matches!(o.focus, Focus::Bar(_)));
    }

    #[test]
    fn menus_move_with_up_and_down_and_pick_with_select() {
        let mut o = Overlay::new(5.0);
        let c = cx();
        o.focus = Focus::Menu(Menu::Quality, 0);
        o.press(Key::Down, &c);
        o.press(Key::Down, &c);
        assert_eq!(o.focus, Focus::Menu(Menu::Quality, 2));
        o.press(Key::Down, &c);
        assert_eq!(o.focus, Focus::Menu(Menu::Quality, 0));
        o.press(Key::Up, &c);
        assert_eq!(o.focus, Focus::Menu(Menu::Quality, 2));
        assert_eq!(o.press(Key::Select, &c), Action::Pick(Menu::Quality, 2));
    }

    #[test]
    fn the_chapter_menu_jumps_with_left_and_right() {
        let mut o = Overlay::new(5.0);
        let c = cx();
        o.focus = Focus::Menu(Menu::Chapters, 1);
        assert_eq!(o.press(Key::Right, &c), Action::ChapterJump(1));
        assert_eq!(o.press(Key::Left, &c), Action::ChapterJump(-1));
    }

    #[test]
    fn chapter_jumps_go_forward_and_restart_the_current_one_first() {
        let ch = [0.0, 300.0, 900.0];
        assert_eq!(jump_chapter(&ch, 100.0, 1), Some(300.0));
        assert_eq!(jump_chapter(&ch, 950.0, 1), None);
        assert_eq!(jump_chapter(&ch, 320.0, -1), Some(300.0));
        assert_eq!(jump_chapter(&ch, 301.0, -1), Some(0.0));
        assert_eq!(jump_chapter(&[], 10.0, 1), None);
        assert_eq!(chapter_index(&ch, 899.0), Some(1));
    }

    #[test]
    fn skip_intro_takes_focus_with_up_or_down_and_select_skips() {
        let mut o = Overlay::new(5.0);
        let mut c = cx();
        c.skip_offered = true;
        o.focus = Focus::Bar(2);
        o.press(Key::Down, &c);
        assert!(o.skip_focused);
        assert_eq!(o.press(Key::Select, &c), Action::Skip);
        assert!(!o.skip_focused);
    }

    #[test]
    fn select_with_the_bar_hidden_goes_to_skip_when_it_is_offered() {
        let mut o = Overlay::new(5.0);
        let mut c = cx();
        c.skip_offered = true;
        assert_eq!(o.press(Key::Select, &c), Action::None);
        assert!(o.skip_focused);
        assert_eq!(o.press(Key::Select, &c), Action::Skip);
    }

    #[test]
    fn the_next_episode_card_plays_on_select_and_cancels_on_back() {
        let mut o = Overlay::new(5.0);
        let mut c = cx();
        c.card_offered = true;
        assert_eq!(o.press(Key::Select, &c), Action::None);
        assert!(o.card_focused);
        assert_eq!(o.press(Key::Select, &c), Action::NextEpisode);
        let mut o = Overlay::new(5.0);
        o.card_focused = true;
        assert_eq!(o.back(&c), Action::CancelNext);
        assert!(!o.card_focused);
    }

    #[test]
    fn back_while_the_next_episode_card_counts_down_cancels_it_and_never_stops_playback() {
        let mut c = cx();
        c.card_offered = true;
        let reached_by: [(&str, &[Key]); 4] = [
            ("nothing pressed", &[]),
            ("the bar open", &[Key::Down]),
            ("scrubbing", &[Key::Right]),
            ("the card focused", &[Key::Select]),
        ];
        for (state, keys) in reached_by {
            let mut o = Overlay::new(5.0);
            for k in keys {
                o.press(*k, &c);
            }
            assert_eq!(
                o.back(&c),
                Action::CancelNext,
                "Back with {state} while the card counts down"
            );
            assert!(!o.card_focused, "{state}");
        }
        let mut o = Overlay::new(5.0);
        c.card_offered = false;
        assert_eq!(
            o.back(&c),
            Action::Stop,
            "with no card, Back on a bare picture still leaves playback"
        );
    }

    #[test]
    fn transport_chips_map_to_actions_and_missing_neighbours_do_nothing() {
        let mut o = Overlay::new(5.0);
        let mut c = cx();
        let at = |c: &Context, chip: Chip| c.chips.iter().position(|x| *x == chip).unwrap();
        o.focus = Focus::Bar(at(&c, Chip::Back10));
        assert_eq!(o.press(Key::Select, &c), Action::SeekBy(-10.0));
        o.focus = Focus::Bar(at(&c, Chip::Forward30));
        assert_eq!(o.press(Key::Select, &c), Action::SeekBy(30.0));
        o.focus = Focus::Bar(at(&c, Chip::Volume));
        assert_eq!(o.press(Key::Select, &c), Action::ToggleMute);
        c.has_next = false;
        o.focus = Focus::Bar(at(&c, Chip::Next));
        assert_eq!(o.press(Key::Select, &c), Action::None);
        c.has_prev = false;
        o.focus = Focus::Bar(at(&c, Chip::Previous));
        assert_eq!(o.press(Key::Select, &c), Action::SeekTo(0.0));
    }
}
