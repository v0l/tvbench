use super::keyboard::{Keyboard, Outcome};
use super::{ApiError, QuickConnectState, Server, Session, Ticket, WifiNetwork, normalize_address};
use crate::focus::Key;
use crate::text_field::Edit;

pub const POLL_SECS: f32 = 2.0;
pub const POLL_FAILURES_ALLOWED: u32 = 3;
pub const LINK_GRACE_SECS: f32 = 3.4;

#[derive(Clone, Debug)]
pub enum Screen {
    Starting,
    WifiScanning,
    WifiList {
        networks: Vec<WifiNetwork>,
        selected: usize,
    },
    WifiPassword {
        network: WifiNetwork,
        keyboard: Keyboard,
    },
    WifiConnecting {
        ssid: String,
    },
    WifiFailed {
        ssid: String,
        reason: String,
        selected: usize,
    },
    Discovering,
    ServerList {
        servers: Vec<Server>,
        selected: usize,
    },
    NoServers {
        selected: usize,
    },
    Address {
        keyboard: Keyboard,
        notice: Option<String>,
    },
    Probing {
        address: String,
    },
    ServerUnreachable {
        address: String,
        reason: String,
        selected: usize,
    },
    SignInStarting {
        server: Server,
    },
    QuickConnect {
        server: Server,
        code: Option<String>,
        selected: usize,
    },
    UserName {
        server: Server,
        keyboard: Keyboard,
        notice: Option<String>,
    },
    Password {
        server: Server,
        user: String,
        keyboard: Keyboard,
    },
    SigningIn {
        server: Server,
    },
    SignInFailed {
        server: Server,
        reason: String,
        selected: usize,
    },
    Saving {
        server: Server,
    },
    Done {
        server: Server,
    },
}

#[derive(Clone, Debug)]
pub enum Reply {
    Scanned(Result<Vec<WifiNetwork>, String>),
    WifiConnected(Result<(), String>),
    Discovered(Result<Vec<Server>, String>),
    Probed(Result<Server, ApiError>),
    QuickConnectStarted(Result<Ticket, ApiError>),
    QuickConnectPolled(Result<QuickConnectState, ApiError>),
    SessionOpened(Result<Session, ApiError>),
    Saved(Result<(), String>),
}

#[derive(Clone, Debug)]
pub enum Event {
    Boot { has_ethernet: bool },
    LinkChanged { has_ethernet: bool },
    Key(Key),
    Text(char),
    Backspace,
    Edit(Edit),
    Submit,
    Highlight(usize),
    FocusCell(usize, usize),
    Nav(crate::focus::Nav),
    Tick(f32),
    Reply { id: u64, reply: Reply },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    ScanWifi,
    ConnectWifi {
        ssid: String,
        password: Option<String>,
    },
    Discover,
    Probe {
        address: String,
    },
    StartQuickConnect {
        address: String,
    },
    PollQuickConnect {
        address: String,
        secret: String,
    },
    OpenQuickConnectSession {
        address: String,
        secret: String,
    },
    Login {
        address: String,
        user: String,
        password: String,
    },
    Save {
        server: Server,
        session: Session,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub id: u64,
    pub action: Action,
}

#[derive(Clone, Debug)]
pub struct Setup {
    pub screen: Screen,
    pub has_ethernet: bool,
    next_id: u64,
    pending: Option<u64>,
    networks: Vec<WifiNetwork>,
    servers: Vec<Server>,
    ticket: Option<Ticket>,
    poll_clock: f32,
    poll_failures: u32,
    pub finished: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self::new()
    }
}

impl Setup {
    pub fn new() -> Setup {
        Setup {
            screen: Screen::Starting,
            has_ethernet: false,
            next_id: 1,
            pending: None,
            networks: Vec::new(),
            servers: Vec::new(),
            ticket: None,
            poll_clock: 0.0,
            poll_failures: 0,
            finished: false,
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.pending.is_some()
    }

    fn issue(&mut self, action: Action) -> Effect {
        let id = self.next_id;
        self.next_id += 1;
        self.pending = Some(id);
        Effect { id, action }
    }

    fn cancel(&mut self) {
        self.pending = None;
        self.ticket = None;
        self.poll_clock = 0.0;
        self.poll_failures = 0;
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Boot { has_ethernet } => self.boot(has_ethernet),
            Event::LinkChanged { has_ethernet } => self.link_changed(has_ethernet),
            Event::Key(k) => self.key(k),
            Event::Text(c) => {
                if let Some(kb) = self.keyboard_mut() {
                    kb.type_char(c);
                }
                Vec::new()
            }
            Event::Backspace => {
                if let Some(kb) = self.keyboard_mut() {
                    kb.backspace();
                }
                Vec::new()
            }
            Event::Edit(e) => {
                if let Some(kb) = self.keyboard_mut() {
                    kb.edit(e);
                }
                Vec::new()
            }
            Event::Submit => {
                if self.keyboard().is_some() {
                    self.keyboard_done()
                } else {
                    Vec::new()
                }
            }
            Event::Highlight(i) => {
                if let Some(s) = self.selected_mut() {
                    *s = i;
                }
                Vec::new()
            }
            Event::FocusCell(r, c) => {
                if let Some(kb) = self.keyboard_mut() {
                    kb.focus_cell(r, c);
                }
                Vec::new()
            }
            Event::Nav(n) => {
                if let Some(kb) = self.keyboard_mut() {
                    kb.navigate(n);
                    return Vec::new();
                }
                let rows = self.menu_rows();
                if rows == 0 {
                    return Vec::new();
                }
                let last = rows as i32 - 1;
                let cur = self.selected() as i32;
                let to = match n {
                    crate::focus::Nav::Tab(true) => cur + 1,
                    crate::focus::Nav::Tab(false) => cur - 1,
                    crate::focus::Nav::Jump(crate::focus::Jump::First) => 0,
                    crate::focus::Nav::Jump(crate::focus::Jump::Last) => last,
                    crate::focus::Nav::Jump(crate::focus::Jump::PageDown) => cur + 3,
                    crate::focus::Nav::Jump(crate::focus::Jump::PageUp) => cur - 3,
                    crate::focus::Nav::Jump(crate::focus::Jump::RowStart) => 0,
                    crate::focus::Nav::Jump(crate::focus::Jump::RowEnd) => last,
                    crate::focus::Nav::Point(r, _) => r as i32,
                };
                if let Some(s) = self.selected_mut() {
                    *s = to.clamp(0, last) as usize;
                }
                Vec::new()
            }
            Event::Tick(dt) => self.tick(dt),
            Event::Reply { id, reply } => {
                if self.pending != Some(id) {
                    return Vec::new();
                }
                self.pending = None;
                self.reply(reply)
            }
        }
    }

    pub fn keyboard(&self) -> Option<&Keyboard> {
        match &self.screen {
            Screen::WifiPassword { keyboard, .. }
            | Screen::Address { keyboard, .. }
            | Screen::UserName { keyboard, .. }
            | Screen::Password { keyboard, .. } => Some(keyboard),
            _ => None,
        }
    }

    fn keyboard_mut(&mut self) -> Option<&mut Keyboard> {
        match &mut self.screen {
            Screen::WifiPassword { keyboard, .. }
            | Screen::Address { keyboard, .. }
            | Screen::UserName { keyboard, .. }
            | Screen::Password { keyboard, .. } => Some(keyboard),
            _ => None,
        }
    }

    fn boot(&mut self, has_ethernet: bool) -> Vec<Effect> {
        if !matches!(self.screen, Screen::Starting) {
            return Vec::new();
        }
        self.has_ethernet = has_ethernet;
        if has_ethernet {
            self.start_discovery()
        } else {
            self.poll_clock = 0.0;
            Vec::new()
        }
    }

    fn link_changed(&mut self, has_ethernet: bool) -> Vec<Effect> {
        let waiting_for_wifi = matches!(
            self.screen,
            Screen::Starting | Screen::WifiScanning | Screen::WifiList { .. }
        );
        if has_ethernet && waiting_for_wifi {
            self.has_ethernet = true;
            return self.start_discovery();
        }
        Vec::new()
    }

    fn start_scan(&mut self) -> Vec<Effect> {
        self.cancel();
        self.screen = Screen::WifiScanning;
        vec![self.issue(Action::ScanWifi)]
    }

    fn start_discovery(&mut self) -> Vec<Effect> {
        self.cancel();
        self.screen = Screen::Discovering;
        vec![self.issue(Action::Discover)]
    }

    fn connect_wifi(&mut self, ssid: String, password: Option<String>) -> Vec<Effect> {
        self.cancel();
        self.screen = Screen::WifiConnecting { ssid: ssid.clone() };
        vec![self.issue(Action::ConnectWifi { ssid, password })]
    }

    fn begin_sign_in(&mut self, server: Server) -> Vec<Effect> {
        self.cancel();
        let address = server.address.clone();
        self.screen = Screen::SignInStarting { server };
        vec![self.issue(Action::StartQuickConnect { address })]
    }

    fn user_name_screen(&mut self, server: Server, notice: Option<String>) {
        self.cancel();
        self.screen = Screen::UserName {
            server,
            keyboard: Keyboard::new(false, "Next"),
            notice,
        };
    }

    fn show_servers(&mut self) {
        self.cancel();
        self.screen = if self.servers.is_empty() {
            Screen::NoServers { selected: 0 }
        } else {
            Screen::ServerList {
                servers: self.servers.clone(),
                selected: 0,
            }
        };
    }

    fn address_screen(&mut self, notice: Option<String>) {
        self.cancel();
        self.screen = Screen::Address {
            keyboard: Keyboard::new(false, "Connect"),
            notice,
        };
    }

    fn wifi_list(&mut self) {
        self.cancel();
        self.screen = Screen::WifiList {
            networks: self.networks.clone(),
            selected: 0,
        };
    }

    fn tick(&mut self, dt: f32) -> Vec<Effect> {
        if matches!(self.screen, Screen::Starting) {
            self.poll_clock += dt;
            if self.poll_clock >= LINK_GRACE_SECS {
                return self.start_scan();
            }
            return Vec::new();
        }
        let Screen::QuickConnect {
            server,
            code: Some(_),
            ..
        } = &self.screen
        else {
            return Vec::new();
        };
        if self.pending.is_some() {
            return Vec::new();
        }
        let Some(ticket) = self.ticket.clone() else {
            return Vec::new();
        };
        self.poll_clock += dt;
        if self.poll_clock < POLL_SECS {
            return Vec::new();
        }
        self.poll_clock = 0.0;
        let address = server.address.clone();
        vec![self.issue(Action::PollQuickConnect {
            address,
            secret: ticket.secret,
        })]
    }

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
                self.start_discovery()
            }
            (Reply::WifiConnected(Err(reason)), Screen::WifiConnecting { ssid }) => {
                self.screen = Screen::WifiFailed {
                    ssid,
                    reason,
                    selected: 0,
                };
                Vec::new()
            }
            (Reply::Discovered(r), Screen::Discovering) => {
                self.servers = r.unwrap_or_default();
                if self.servers.len() == 1 {
                    let server = self.servers[0].clone();
                    self.begin_sign_in(server)
                } else {
                    self.show_servers();
                    Vec::new()
                }
            }
            (Reply::Probed(Ok(server)), Screen::Probing { .. }) => {
                if !self.servers.iter().any(|s| s.id == server.id) {
                    self.servers.push(server.clone());
                }
                self.begin_sign_in(server)
            }
            (Reply::Probed(Err(e)), Screen::Probing { address }) => {
                self.screen = Screen::ServerUnreachable {
                    address,
                    reason: e.message().to_string(),
                    selected: 0,
                };
                Vec::new()
            }
            (Reply::QuickConnectStarted(Ok(ticket)), Screen::SignInStarting { server }) => {
                self.poll_clock = 0.0;
                self.poll_failures = 0;
                self.screen = Screen::QuickConnect {
                    server,
                    code: Some(ticket.code.clone()),
                    selected: 0,
                };
                self.ticket = Some(ticket);
                Vec::new()
            }
            (Reply::QuickConnectStarted(Ok(ticket)), Screen::QuickConnect { server, .. }) => {
                self.poll_clock = 0.0;
                self.poll_failures = 0;
                self.screen = Screen::QuickConnect {
                    server,
                    code: Some(ticket.code.clone()),
                    selected: 0,
                };
                self.ticket = Some(ticket);
                Vec::new()
            }
            (
                Reply::QuickConnectStarted(Err(ApiError::Rejected(_))),
                Screen::SignInStarting { server },
            ) => {
                self.user_name_screen(
                    server,
                    Some("Quick Connect is switched off on this server".into()),
                );
                Vec::new()
            }
            (Reply::QuickConnectStarted(Err(e)), Screen::SignInStarting { .. })
            | (Reply::QuickConnectStarted(Err(e)), Screen::QuickConnect { .. }) => {
                let server = self.current_server();
                self.screen = match server {
                    Some(server) => Screen::SignInFailed {
                        server,
                        reason: e.message().to_string(),
                        selected: 0,
                    },
                    None => Screen::NoServers { selected: 0 },
                };
                Vec::new()
            }
            (Reply::QuickConnectPolled(r), Screen::QuickConnect { server, .. }) => {
                self.quick_polled(r, server)
            }
            (Reply::SessionOpened(Ok(session)), Screen::SigningIn { server }) => {
                self.cancel();
                self.screen = Screen::Saving {
                    server: server.clone(),
                };
                vec![self.issue(Action::Save { server, session })]
            }
            (Reply::SessionOpened(Err(e)), Screen::SigningIn { server }) => {
                let reason = match e {
                    ApiError::Rejected(_) => "The user name or password was not accepted".into(),
                    ApiError::Unreachable(m) => m,
                };
                self.screen = Screen::SignInFailed {
                    server,
                    reason,
                    selected: 0,
                };
                Vec::new()
            }
            (Reply::Saved(Ok(())), Screen::Saving { server }) => {
                self.finished = true;
                self.screen = Screen::Done { server };
                Vec::new()
            }
            (Reply::Saved(Err(reason)), Screen::Saving { server }) => {
                self.screen = Screen::SignInFailed {
                    server,
                    reason: format!("Could not save the sign in: {reason}"),
                    selected: 0,
                };
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn current_server(&self) -> Option<Server> {
        match &self.screen {
            Screen::SignInStarting { server }
            | Screen::QuickConnect { server, .. }
            | Screen::UserName { server, .. }
            | Screen::Password { server, .. }
            | Screen::SigningIn { server }
            | Screen::SignInFailed { server, .. }
            | Screen::Saving { server } => Some(server.clone()),
            _ => None,
        }
    }

    fn quick_polled(
        &mut self,
        r: Result<QuickConnectState, ApiError>,
        server: Server,
    ) -> Vec<Effect> {
        match r {
            Ok(QuickConnectState::Pending) => {
                self.poll_failures = 0;
                Vec::new()
            }
            Ok(QuickConnectState::Authorized) => {
                let secret = self.ticket.take().map(|t| t.secret).unwrap_or_default();
                let address = server.address.clone();
                self.cancel();
                self.screen = Screen::SigningIn { server };
                vec![self.issue(Action::OpenQuickConnectSession { address, secret })]
            }
            Ok(QuickConnectState::Expired) => {
                let address = server.address.clone();
                self.ticket = None;
                self.screen = Screen::QuickConnect {
                    server,
                    code: None,
                    selected: 0,
                };
                vec![self.issue(Action::StartQuickConnect { address })]
            }
            Err(e) => {
                self.poll_failures += 1;
                if self.poll_failures >= POLL_FAILURES_ALLOWED {
                    self.cancel();
                    self.screen = Screen::SignInFailed {
                        server,
                        reason: e.message().to_string(),
                        selected: 0,
                    };
                }
                Vec::new()
            }
        }
    }

    fn key(&mut self, key: Key) -> Vec<Effect> {
        if let Some(kb) = self.keyboard_mut() {
            return match kb.press(key) {
                Outcome::None => Vec::new(),
                Outcome::Back => self.keyboard_back(),
                Outcome::Done => self.keyboard_done(),
            };
        }
        let rows = self.menu_rows();
        if rows == 0 {
            return if key == Key::Back {
                self.back_from_waiting()
            } else {
                Vec::new()
            };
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
            Key::Back => self.menu_back(),
            _ => Vec::new(),
        }
    }

    fn menu_rows(&self) -> usize {
        match &self.screen {
            Screen::WifiList { networks, .. } => networks.len() + 1,
            Screen::WifiFailed { .. } => 2,
            Screen::ServerList { servers, .. } => servers.len() + 2,
            Screen::NoServers { .. } => {
                if self.has_ethernet {
                    2
                } else {
                    3
                }
            }
            Screen::ServerUnreachable { .. } => 3,
            Screen::QuickConnect { .. } => 2,
            Screen::SignInFailed { .. } => 3,
            _ => 0,
        }
    }

    fn selected_mut(&mut self) -> Option<&mut usize> {
        match &mut self.screen {
            Screen::WifiList { selected, .. }
            | Screen::WifiFailed { selected, .. }
            | Screen::ServerList { selected, .. }
            | Screen::NoServers { selected }
            | Screen::ServerUnreachable { selected, .. }
            | Screen::QuickConnect { selected, .. }
            | Screen::SignInFailed { selected, .. } => Some(selected),
            _ => None,
        }
    }

    pub fn selected(&self) -> usize {
        match &self.screen {
            Screen::WifiList { selected, .. }
            | Screen::WifiFailed { selected, .. }
            | Screen::ServerList { selected, .. }
            | Screen::NoServers { selected }
            | Screen::ServerUnreachable { selected, .. }
            | Screen::QuickConnect { selected, .. }
            | Screen::SignInFailed { selected, .. } => *selected,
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
        match self.screen.clone() {
            Screen::WifiConnecting { .. } => {
                self.wifi_list();
                Vec::new()
            }
            Screen::Discovering | Screen::Probing { .. } => {
                self.cancel();
                if self.has_ethernet || self.networks.is_empty() {
                    self.screen = Screen::NoServers { selected: 0 };
                } else {
                    self.wifi_list();
                }
                Vec::new()
            }
            Screen::SignInStarting { .. } | Screen::SigningIn { .. } => {
                self.show_servers();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn menu_back(&mut self) -> Vec<Effect> {
        match self.screen.clone() {
            Screen::WifiFailed { .. } => {
                self.wifi_list();
                Vec::new()
            }
            Screen::ServerUnreachable { .. } => {
                self.show_servers();
                Vec::new()
            }
            Screen::QuickConnect { .. } => {
                self.show_servers();
                Vec::new()
            }
            Screen::SignInFailed { .. } => {
                self.show_servers();
                Vec::new()
            }
            Screen::ServerList { .. } | Screen::NoServers { .. } if !self.has_ethernet => {
                if self.networks.is_empty() {
                    self.start_scan()
                } else {
                    self.wifi_list();
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }

    fn keyboard_back(&mut self) -> Vec<Effect> {
        match self.screen.clone() {
            Screen::WifiPassword { .. } => {
                self.wifi_list();
                Vec::new()
            }
            Screen::Address { .. } => {
                self.show_servers();
                Vec::new()
            }
            Screen::UserName { .. } => {
                self.show_servers();
                Vec::new()
            }
            Screen::Password { server, .. } => {
                self.user_name_screen(server, None);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn keyboard_done(&mut self) -> Vec<Effect> {
        match self.screen.clone() {
            Screen::WifiPassword { network, keyboard } => {
                if keyboard.text().is_empty() {
                    return Vec::new();
                }
                self.connect_wifi(network.ssid, Some(keyboard.text().to_string()))
            }
            Screen::Address { keyboard, .. } => match normalize_address(keyboard.text()) {
                Some(address) => {
                    self.cancel();
                    self.screen = Screen::Probing {
                        address: address.clone(),
                    };
                    vec![self.issue(Action::Probe { address })]
                }
                None => {
                    self.screen = Screen::Address {
                        keyboard,
                        notice: Some(
                            "That is not an address. Try 192.168.1.20 or media.example.org".into(),
                        ),
                    };
                    Vec::new()
                }
            },
            Screen::UserName {
                server, keyboard, ..
            } => {
                let user = keyboard.text().trim().to_string();
                if user.is_empty() {
                    return Vec::new();
                }
                self.screen = Screen::Password {
                    server,
                    user,
                    keyboard: Keyboard::new(true, "Sign in"),
                };
                Vec::new()
            }
            Screen::Password {
                server,
                user,
                keyboard,
            } => {
                self.cancel();
                let address = server.address.clone();
                self.screen = Screen::SigningIn { server };
                vec![self.issue(Action::Login {
                    address,
                    user,
                    password: keyboard.text().to_string(),
                })]
            }
            _ => Vec::new(),
        }
    }

    fn select(&mut self) -> Vec<Effect> {
        let selected = self.selected();
        match self.screen.clone() {
            Screen::WifiList { networks, .. } => match networks.get(selected) {
                Some(n) if n.secured => {
                    self.screen = Screen::WifiPassword {
                        network: n.clone(),
                        keyboard: Keyboard::new(true, "Join"),
                    };
                    Vec::new()
                }
                Some(n) => self.connect_wifi(n.ssid.clone(), None),
                None => self.start_scan(),
            },
            Screen::WifiFailed { ssid, .. } => {
                if selected == 0 {
                    match self.networks.iter().find(|n| n.ssid == ssid).cloned() {
                        Some(n) if n.secured => {
                            self.screen = Screen::WifiPassword {
                                network: n,
                                keyboard: Keyboard::new(true, "Join"),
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
            Screen::ServerList { servers, .. } => {
                if let Some(server) = servers.get(selected) {
                    self.begin_sign_in(server.clone())
                } else if selected == servers.len() {
                    self.address_screen(None);
                    Vec::new()
                } else {
                    self.start_discovery()
                }
            }
            Screen::NoServers { .. } => match selected {
                0 => self.start_discovery(),
                1 => {
                    self.address_screen(None);
                    Vec::new()
                }
                _ => {
                    if self.networks.is_empty() {
                        self.start_scan()
                    } else {
                        self.wifi_list();
                        Vec::new()
                    }
                }
            },
            Screen::ServerUnreachable { address, .. } => match selected {
                0 => {
                    self.cancel();
                    self.screen = Screen::Probing {
                        address: address.clone(),
                    };
                    vec![self.issue(Action::Probe { address })]
                }
                1 => {
                    self.address_screen(None);
                    Vec::new()
                }
                _ => self.start_discovery(),
            },
            Screen::QuickConnect { server, .. } => {
                if selected == 0 {
                    self.user_name_screen(server, None);
                } else {
                    self.show_servers();
                }
                Vec::new()
            }
            Screen::SignInFailed { server, .. } => match selected {
                0 => {
                    self.user_name_screen(server, None);
                    Vec::new()
                }
                1 => self.begin_sign_in(server),
                _ => {
                    self.show_servers();
                    Vec::new()
                }
            },
            _ => Vec::new(),
        }
    }
}
