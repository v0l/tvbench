use std::sync::Arc;

#[cfg(feature = "os")]
use super::WifiNetwork;
use crate::sources::editor::{self, Editor, Outcome as EditorOutcome};
use glass_bench_core::focus::Key;
use glass_bench_core::keyboard::Keyboard;
#[cfg(feature = "os")]
use glass_bench_core::keyboard::Outcome;
use glass_bench_core::text_field::Edit;

#[cfg(feature = "os")]
pub const LINK_GRACE_SECS: f32 = 3.4;

pub type EditorFactory = Arc<dyn Fn() -> Editor + Send + Sync>;

#[derive(Clone, Debug)]
pub enum Screen {
    Starting,
    #[cfg(feature = "os")]
    WifiScanning,
    #[cfg(feature = "os")]
    WifiList {
        networks: Vec<WifiNetwork>,
        selected: usize,
    },
    #[cfg(feature = "os")]
    WifiPassword {
        network: WifiNetwork,
        keyboard: Box<Keyboard>,
    },
    #[cfg(feature = "os")]
    WifiConnecting {
        ssid: String,
    },
    #[cfg(feature = "os")]
    WifiFailed {
        ssid: String,
        reason: String,
        selected: usize,
    },
    NoNetwork {
        selected: usize,
    },
    Sources,
    AddAnother {
        selected: usize,
    },
    Done {
        added: usize,
    },
}

#[derive(Clone, Debug)]
pub enum Reply {
    Linked(bool),
    #[cfg(feature = "os")]
    Scanned(Result<Vec<WifiNetwork>, String>),
    #[cfg(feature = "os")]
    WifiConnected(Result<(), String>),
    Source(u64, editor::Reply),
    Marked,
}

#[derive(Clone, Debug)]
pub enum Event {
    Boot { has_ethernet: bool },
    LinkChanged { has_ethernet: bool },
    Key(Key),
    Back,
    Text(char),
    Backspace,
    Edit(Edit),
    Submit,
    Highlight(usize),
    FocusCell(usize, usize),
    Nav(glass_bench_core::focus::Nav),
    Tick(f32),
    Reply { id: u64, reply: Reply },
}

#[derive(Clone, Debug)]
pub enum Action {
    #[cfg(feature = "os")]
    ScanWifi,
    #[cfg(feature = "os")]
    ConnectWifi {
        ssid: String,
        password: Option<String>,
    },
    CheckLink,
    Source(u64, editor::Effect),
    MarkDone,
}

#[derive(Clone, Debug)]
pub struct Effect {
    pub id: u64,
    pub action: Action,
}

pub struct Setup {
    pub screen: Screen,
    pub has_ethernet: bool,
    factory: EditorFactory,
    editor: Option<Editor>,
    generation: u64,
    next_id: u64,
    pending: Option<u64>,
    #[cfg(feature = "os")]
    networks: Vec<WifiNetwork>,
    poll_clock: f32,
    added: usize,
    pub scan_after: Option<String>,
    pub finished: bool,
}

impl Setup {
    pub fn new(factory: EditorFactory) -> Setup {
        Setup {
            screen: Screen::Starting,
            has_ethernet: false,
            factory,
            editor: None,
            generation: 0,
            next_id: 1,
            pending: None,
            #[cfg(feature = "os")]
            networks: Vec::new(),
            poll_clock: 0.0,
            added: 0,
            scan_after: None,
            finished: false,
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.pending.is_some() || self.editor.as_ref().is_some_and(|e| e.is_waiting())
    }

    pub fn editor(&self) -> Option<&Editor> {
        self.editor.as_ref()
    }

    pub fn can_go_back(&self) -> bool {
        match &self.screen {
            #[cfg(feature = "os")]
            Screen::WifiPassword { .. } | Screen::WifiFailed { .. } => true,
            Screen::Sources => match self.editor.as_ref().map(|e| &e.stage) {
                Some(
                    editor::Stage::Form { .. }
                    | editor::Stage::Keyboard { .. }
                    | editor::Stage::Folder { .. }
                    | editor::Stage::QuickConnect { .. },
                ) => true,
                Some(editor::Stage::Pick { .. }) => self.added > 0 || self.needs_wifi(),
                _ => false,
            },
            _ => false,
        }
    }

    pub fn editor_mut(&mut self) -> Option<&mut Editor> {
        self.editor.as_mut()
    }

    pub fn added(&self) -> usize {
        self.added
    }

    fn issue(&mut self, action: Action) -> Effect {
        let id = self.next_id;
        self.next_id += 1;
        self.pending = Some(id);
        Effect { id, action }
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.poll_clock = 0.0;
    }

    fn wrap(&self, effects: Vec<editor::Effect>) -> Vec<Effect> {
        let generation = self.generation;
        effects
            .into_iter()
            .map(|e| Effect {
                id: e.id,
                action: Action::Source(generation, e),
            })
            .collect()
    }

    fn feed(&mut self, event: editor::Event) -> Vec<Effect> {
        let Some(ed) = self.editor.as_mut() else {
            return Vec::new();
        };
        let fx = ed.handle(event);
        let mut out = self.wrap(fx);
        out.extend(self.check_outcome());
        out
    }

    fn check_outcome(&mut self) -> Vec<Effect> {
        let Some(outcome) = self.editor.as_mut().and_then(|e| e.outcome.take()) else {
            return Vec::new();
        };
        match outcome {
            EditorOutcome::Saved { .. } | EditorOutcome::Scan { .. } => {
                if let EditorOutcome::Scan { id } = outcome {
                    self.scan_after = Some(id);
                }
                self.added += 1;
                self.editor = None;
                self.generation += 1;
                self.screen = Screen::AddAnother { selected: 0 };
                Vec::new()
            }
            EditorOutcome::Skipped => {
                self.editor = None;
                self.generation += 1;
                self.finish(true)
            }
            EditorOutcome::Cancelled => {
                if self.added > 0 {
                    self.editor = None;
                    self.generation += 1;
                    self.screen = Screen::AddAnother { selected: 0 };
                } else if self.needs_wifi() {
                    self.editor = None;
                    self.generation += 1;
                    self.wifi_list_or_scan();
                } else {
                    return self.enter_sources();
                }
                Vec::new()
            }
        }
    }

    #[cfg(feature = "os")]
    fn needs_wifi(&self) -> bool {
        !self.has_ethernet
    }

    #[cfg(not(feature = "os"))]
    fn needs_wifi(&self) -> bool {
        false
    }

    #[cfg(not(feature = "os"))]
    fn wifi_list_or_scan(&mut self) -> Vec<Effect> {
        Vec::new()
    }

    #[cfg(feature = "os")]
    fn wifi_list_or_scan(&mut self) -> Vec<Effect> {
        if self.networks.is_empty() {
            self.start_scan()
        } else {
            self.wifi_list();
            Vec::new()
        }
    }

    fn finish(&mut self, mark: bool) -> Vec<Effect> {
        self.finished = true;
        self.screen = Screen::Done { added: self.added };
        if mark {
            vec![self.issue(Action::MarkDone)]
        } else {
            Vec::new()
        }
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Boot { has_ethernet } => self.boot(has_ethernet),
            Event::LinkChanged { has_ethernet } => self.link_changed(has_ethernet),
            Event::Key(k) => self.key(k),
            Event::Back => self.back(),
            Event::Text(c) => {
                if let Some(kb) = self.wifi_keyboard_mut() {
                    kb.type_char(c);
                    Vec::new()
                } else {
                    self.feed(editor::Event::Text(c))
                }
            }
            Event::Backspace => {
                if let Some(kb) = self.wifi_keyboard_mut() {
                    kb.backspace();
                    Vec::new()
                } else {
                    self.feed(editor::Event::Backspace)
                }
            }
            Event::Edit(e) => {
                if let Some(kb) = self.wifi_keyboard_mut() {
                    kb.edit(e);
                    Vec::new()
                } else {
                    self.feed(editor::Event::Edit(e))
                }
            }
            Event::Submit => {
                #[cfg(feature = "os")]
                if self.wifi_keyboard_mut().is_some() {
                    return self.wifi_keyboard_done();
                }
                self.feed(editor::Event::Submit)
            }
            Event::Highlight(i) => {
                if matches!(self.screen, Screen::Sources) {
                    return self.feed(editor::Event::Highlight(i));
                }
                if let Some(s) = self.selected_mut() {
                    *s = i;
                }
                Vec::new()
            }
            Event::FocusCell(r, c) => {
                if let Some(kb) = self.wifi_keyboard_mut() {
                    kb.focus_cell(r, c);
                    Vec::new()
                } else {
                    self.feed(editor::Event::FocusCell(r, c))
                }
            }
            Event::Nav(n) => self.nav(n),
            Event::Tick(dt) => self.tick(dt),
            Event::Reply { id, reply } => match reply {
                Reply::Source(generation, r) => {
                    if generation != self.generation {
                        return Vec::new();
                    }
                    self.feed(editor::Event::Reply { id, reply: r })
                }
                Reply::Linked(up) => self.link_changed(up),
                Reply::Marked => {
                    if self.pending == Some(id) {
                        self.pending = None;
                    }
                    Vec::new()
                }
                #[cfg(feature = "os")]
                other => {
                    if self.pending != Some(id) {
                        return Vec::new();
                    }
                    self.pending = None;
                    self.reply(other)
                }
            },
        }
    }

    fn nav(&mut self, n: glass_bench_core::focus::Nav) -> Vec<Effect> {
        if let Some(kb) = self.wifi_keyboard_mut() {
            kb.navigate(n);
            return Vec::new();
        }
        if matches!(self.screen, Screen::Sources) {
            return self.feed(editor::Event::Nav(n));
        }
        let rows = self.menu_rows();
        if rows == 0 {
            return Vec::new();
        }
        let last = rows as i32 - 1;
        let cur = self.selected() as i32;
        let to = match n {
            glass_bench_core::focus::Nav::Tab(true) => cur + 1,
            glass_bench_core::focus::Nav::Tab(false) => cur - 1,
            glass_bench_core::focus::Nav::Jump(glass_bench_core::focus::Jump::First) => 0,
            glass_bench_core::focus::Nav::Jump(glass_bench_core::focus::Jump::Last) => last,
            glass_bench_core::focus::Nav::Jump(glass_bench_core::focus::Jump::PageDown) => cur + 3,
            glass_bench_core::focus::Nav::Jump(glass_bench_core::focus::Jump::PageUp) => cur - 3,
            glass_bench_core::focus::Nav::Jump(glass_bench_core::focus::Jump::RowStart) => 0,
            glass_bench_core::focus::Nav::Jump(glass_bench_core::focus::Jump::RowEnd) => last,
            glass_bench_core::focus::Nav::Point(r, _) => r as i32,
        };
        if let Some(s) = self.selected_mut() {
            *s = to.clamp(0, last) as usize;
        }
        Vec::new()
    }

    pub fn keyboard(&self) -> Option<&Keyboard> {
        match &self.screen {
            #[cfg(feature = "os")]
            Screen::WifiPassword { keyboard, .. } => Some(keyboard.as_ref()),
            Screen::Sources => self.editor.as_ref().and_then(|e| e.keyboard()),
            _ => None,
        }
    }

    #[cfg(not(feature = "os"))]
    fn wifi_keyboard_mut(&mut self) -> Option<&mut Keyboard> {
        None
    }

    #[cfg(feature = "os")]
    fn wifi_keyboard_mut(&mut self) -> Option<&mut Keyboard> {
        match &mut self.screen {
            Screen::WifiPassword { keyboard, .. } => Some(keyboard.as_mut()),
            _ => None,
        }
    }

    fn boot(&mut self, has_ethernet: bool) -> Vec<Effect> {
        if !matches!(self.screen, Screen::Starting) {
            return Vec::new();
        }
        self.has_ethernet = has_ethernet;
        if has_ethernet {
            self.enter_sources()
        } else if cfg!(not(feature = "os")) {
            self.screen = Screen::NoNetwork { selected: 0 };
            Vec::new()
        } else {
            self.poll_clock = 0.0;
            Vec::new()
        }
    }

    #[cfg(not(feature = "os"))]
    fn link_changed(&mut self, has_ethernet: bool) -> Vec<Effect> {
        if has_ethernet && matches!(self.screen, Screen::NoNetwork { .. }) {
            self.has_ethernet = true;
            return self.enter_sources();
        }
        Vec::new()
    }

    #[cfg(feature = "os")]
    fn link_changed(&mut self, has_ethernet: bool) -> Vec<Effect> {
        let waiting_for_wifi = matches!(
            self.screen,
            Screen::Starting | Screen::WifiScanning | Screen::WifiList { .. }
        );
        if has_ethernet && waiting_for_wifi {
            self.has_ethernet = true;
            return self.enter_sources();
        }
        Vec::new()
    }

    #[cfg(feature = "os")]
    fn start_scan(&mut self) -> Vec<Effect> {
        self.cancel();
        self.screen = Screen::WifiScanning;
        vec![self.issue(Action::ScanWifi)]
    }

    fn enter_sources(&mut self) -> Vec<Effect> {
        self.cancel();
        self.generation += 1;
        let mut ed = (self.factory)();
        if self.added == 0 {
            ed = ed.with_skip_card();
        }
        let fx = ed.detect();
        self.editor = Some(ed);
        self.screen = Screen::Sources;
        self.wrap(fx)
    }

    #[cfg(feature = "os")]
    fn connect_wifi(&mut self, ssid: String, password: Option<String>) -> Vec<Effect> {
        self.cancel();
        self.screen = Screen::WifiConnecting { ssid: ssid.clone() };
        vec![self.issue(Action::ConnectWifi { ssid, password })]
    }

    #[cfg(feature = "os")]
    fn wifi_list(&mut self) {
        self.cancel();
        self.screen = Screen::WifiList {
            networks: self.networks.clone(),
            selected: 0,
        };
    }

    fn tick(&mut self, dt: f32) -> Vec<Effect> {
        match self.screen {
            Screen::Starting => {
                self.poll_clock += dt;
                #[cfg(feature = "os")]
                if self.poll_clock >= LINK_GRACE_SECS {
                    return self.start_scan();
                }
                Vec::new()
            }
            Screen::Sources => self.feed(editor::Event::Tick(dt)),
            _ => Vec::new(),
        }
    }

    #[cfg(feature = "os")]
    fn reply(&mut self, reply: Reply) -> Vec<Effect> {
        match (reply, self.screen.clone()) {
            (Reply::Scanned(r), Screen::WifiScanning) => {
                self.networks = r.unwrap_or_default();
                self.networks.sort_by_key(|a| std::cmp::Reverse(a.signal));
                self.networks.dedup_by(|a, b| a.ssid == b.ssid);
                self.wifi_list();
                Vec::new()
            }
            (Reply::WifiConnected(Ok(())), Screen::WifiConnecting { .. }) => {
                self.has_ethernet = false;
                self.enter_sources()
            }
            (Reply::WifiConnected(Err(reason)), Screen::WifiConnecting { ssid }) => {
                self.screen = Screen::WifiFailed {
                    ssid,
                    reason,
                    selected: 0,
                };
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn key(&mut self, key: Key) -> Vec<Effect> {
        #[cfg(feature = "os")]
        if let Screen::WifiPassword { keyboard, .. } = &mut self.screen {
            return match keyboard.press(key) {
                Outcome::None => Vec::new(),
                Outcome::Back => {
                    self.wifi_list();
                    Vec::new()
                }
                Outcome::Done => self.wifi_keyboard_done(),
            };
        }
        if matches!(self.screen, Screen::Sources) {
            return self.feed(editor::Event::Key(key));
        }
        let rows = self.menu_rows();
        if rows == 0 {
            return Vec::new();
        }
        match key {
            Key::Up => {
                self.move_selection(-1, rows);
                Vec::new()
            }
            Key::Down => {
                self.move_selection(1, rows);
                Vec::new()
            }
            Key::Select => self.select(),
            _ => Vec::new(),
        }
    }

    fn back(&mut self) -> Vec<Effect> {
        #[cfg(feature = "os")]
        if matches!(self.screen, Screen::WifiPassword { .. }) {
            self.wifi_list();
            return Vec::new();
        }
        if matches!(self.screen, Screen::Sources) {
            return self.feed(editor::Event::Back);
        }
        if self.menu_rows() == 0 {
            return self.back_from_waiting();
        }
        self.menu_back()
    }

    fn menu_rows(&self) -> usize {
        match &self.screen {
            #[cfg(feature = "os")]
            Screen::WifiList { networks, .. } => networks.len() + 1,
            #[cfg(feature = "os")]
            Screen::WifiFailed { .. } => 2,
            Screen::AddAnother { .. } | Screen::NoNetwork { .. } => 2,
            _ => 0,
        }
    }

    fn selected_mut(&mut self) -> Option<&mut usize> {
        match &mut self.screen {
            #[cfg(feature = "os")]
            Screen::WifiList { selected, .. } | Screen::WifiFailed { selected, .. } => {
                Some(selected)
            }
            Screen::AddAnother { selected } | Screen::NoNetwork { selected } => Some(selected),
            _ => None,
        }
    }

    pub fn selected(&self) -> usize {
        match &self.screen {
            #[cfg(feature = "os")]
            Screen::WifiList { selected, .. } | Screen::WifiFailed { selected, .. } => *selected,
            Screen::AddAnother { selected } | Screen::NoNetwork { selected } => *selected,
            Screen::Sources => self.editor.as_ref().map(|e| e.selected()).unwrap_or(0),
            _ => 0,
        }
    }

    fn move_selection(&mut self, delta: i32, rows: usize) {
        if let Some(s) = self.selected_mut() {
            let next = (*s as i32 + delta).clamp(0, rows as i32 - 1);
            *s = next as usize;
        }
    }

    fn back_from_waiting(&mut self) -> Vec<Effect> {
        #[cfg(feature = "os")]
        if matches!(self.screen, Screen::WifiConnecting { .. }) {
            self.wifi_list();
        }
        Vec::new()
    }

    fn menu_back(&mut self) -> Vec<Effect> {
        if matches!(self.screen, Screen::NoNetwork { .. }) {
            return self.enter_sources();
        }
        #[cfg(feature = "os")]
        if matches!(self.screen, Screen::WifiFailed { .. }) {
            self.wifi_list();
        }
        Vec::new()
    }

    #[cfg(feature = "os")]
    fn wifi_keyboard_done(&mut self) -> Vec<Effect> {
        let Screen::WifiPassword { network, keyboard } = self.screen.clone() else {
            return Vec::new();
        };
        if keyboard.text().is_empty() {
            return Vec::new();
        }
        self.connect_wifi(network.ssid, Some(keyboard.text().to_string()))
    }

    fn select(&mut self) -> Vec<Effect> {
        let selected = self.selected();
        match self.screen.clone() {
            #[cfg(feature = "os")]
            Screen::WifiList { networks, .. } => match networks.get(selected) {
                Some(n) if n.secured => {
                    self.screen = Screen::WifiPassword {
                        network: n.clone(),
                        keyboard: Box::new(Keyboard::qwerty(true, "Join")),
                    };
                    Vec::new()
                }
                Some(n) => self.connect_wifi(n.ssid.clone(), None),
                None => self.start_scan(),
            },
            #[cfg(feature = "os")]
            Screen::WifiFailed { ssid, .. } => {
                if selected == 0 {
                    match self.networks.iter().find(|n| n.ssid == ssid).cloned() {
                        Some(n) if n.secured => {
                            self.screen = Screen::WifiPassword {
                                network: n,
                                keyboard: Box::new(Keyboard::qwerty(true, "Join")),
                            };
                            Vec::new()
                        }
                        _ => self.connect_wifi(ssid, None),
                    }
                } else {
                    self.wifi_list();
                    Vec::new()
                }
            }
            Screen::NoNetwork { .. } => {
                if selected == 0 {
                    vec![self.issue(Action::CheckLink)]
                } else {
                    self.enter_sources()
                }
            }
            Screen::AddAnother { .. } => {
                if selected == 0 {
                    self.enter_sources()
                } else {
                    self.finish(false)
                }
            }
            _ => Vec::new(),
        }
    }
}
