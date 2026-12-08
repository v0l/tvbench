use std::sync::Arc;
use std::time::Duration;

use glass_bench_render::{Painter, TextAlign, TextStyle};
use tv_core::focus::{Focus, Key, Nav};
use tv_core::geom::{Color, Rect};
use tv_core::motion::{Tween, curve, time};
use tv_core::netctl::{self, Event, Reply, Request, StaticIp};
use tv_core::netstatus::{
    Check, NetBackend, NetSnapshot, WifiAp, internet_line, run_checks, summary,
};
use tv_core::network::{NetworkState, failure_text};
use tv_core::provider::ProviderError;
use tv_core::setup::Keyboard;
use tv_core::setup::keyboard::Outcome as KeyOutcome;
use tv_core::text_field::{Edit, TextField};

use crate::app::Env;
use crate::jobs::Job;
use crate::osk;
use crate::pointer::Hits;
use crate::stage::Stage;
use crate::ui::{self, INK, paper, txt};
use crate::view_settings::SourceState;

const ROW_PITCH: f32 = 104.0;
const ROW_H: f32 = 92.0;
const ERROR: u32 = 0xff9a8a;
const WAIT_LIMIT: f32 = 45.0;
const LOAD_LIMIT: f32 = 25.0;
const RESCAN_DELAY: f32 = 3.0;
const FIELD_LABELS: [&str; 5] = ["Address", "Prefix or netmask", "Gateway", "DNS 1", "DNS 2"];

#[derive(Clone, Debug, PartialEq)]
enum Page {
    Main,
    Wifi,
    Net(WifiAp),
    Addressing,
    Keep,
    Test,
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    OpenWifi,
    OpenAddr,
    OpenHost,
    OpenTest,
    Close,
    Back,
    Rescan,
    Pick(usize),
    Hidden,
    Connect,
    Disconnect,
    Forget,
    ToggleMode,
    Field(usize),
    Apply,
    Keep,
    RevertNow,
}

#[derive(Clone, Debug)]
struct Row {
    title: String,
    value: String,
    detail: String,
    error: bool,
    act: Option<Act>,
}

fn row(title: &str, value: &str, detail: &str, act: Act) -> Row {
    Row {
        title: title.into(),
        value: value.into(),
        detail: detail.into(),
        error: false,
        act: Some(act),
    }
}

fn info(title: &str, value: &str, detail: &str, error: bool) -> Row {
    Row {
        title: title.into(),
        value: value.into(),
        detail: detail.into(),
        error,
        act: None,
    }
}

#[derive(Clone, Debug)]
enum EntryKind {
    Password { ssid: String, hidden: bool },
    HiddenName,
    Field(usize),
    Hostname,
}

struct Entry {
    kind: EntryKind,
    kb: Keyboard,
    notice: Option<String>,
}

struct Loaded {
    snap: Result<NetSnapshot, String>,
    checks: Vec<Check>,
}

struct Wait {
    id: u64,
    what: String,
    age: f32,
}

type SourceResult = (SourceState, Option<ProviderError>);
type ScanResult = Result<Vec<WifiAp>, String>;

pub struct NetworkView {
    backend: Arc<dyn NetBackend>,
    page: Page,
    entry: Option<Entry>,
    sel: usize,
    first: usize,
    snap: Option<NetSnapshot>,
    aps: Vec<WifiAp>,
    checks: Vec<Check>,
    state: NetworkState,
    load: Option<(Job<Loaded>, f32)>,
    scan: Option<(Job<ScanResult>, f32)>,
    rescan_in: Option<f32>,
    sources: Vec<(String, Job<SourceResult>)>,
    source_rows: Vec<(String, Option<SourceResult>)>,
    waiting: Option<Wait>,
    message: Option<(String, bool)>,
    mode_static: bool,
    fields: [String; 5],
    keep_left: f32,
    keys: ui::FocusAnim,
    last_key_focus: Option<(usize, usize)>,
    appear: Tween,
    t: f32,
    visible: usize,
    hits: Hits,
    closed: bool,
}

impl NetworkView {
    pub fn new(backend: Arc<dyn NetBackend>, state: NetworkState) -> NetworkView {
        let mut appear = Tween::new(0.0);
        appear.retarget(1.0, time::SCREEN, curve::SCREEN);
        let mut v = NetworkView {
            backend,
            page: Page::Main,
            entry: None,
            sel: 0,
            first: 0,
            snap: None,
            aps: Vec::new(),
            checks: Vec::new(),
            state,
            load: None,
            scan: None,
            rescan_in: None,
            sources: Vec::new(),
            source_rows: Vec::new(),
            waiting: None,
            message: None,
            mode_static: false,
            fields: Default::default(),
            keep_left: 0.0,
            keys: ui::FocusAnim::new(),
            last_key_focus: None,
            appear,
            t: 0.0,
            visible: 6,
            hits: Hits::default(),
            closed: false,
        };
        v.reload();
        v.sel = v.first_actionable();
        v
    }

    pub fn finished(&self) -> bool {
        self.closed
    }

    pub fn hits(&self) -> &Hits {
        &self.hits
    }

    pub fn in_text_entry(&self) -> bool {
        self.entry.is_some()
    }

    pub fn field(&self) -> Option<&TextField> {
        self.entry.as_ref().map(|e| &e.kb.field)
    }

    pub fn keyboard(&self) -> Option<&Keyboard> {
        self.entry.as_ref().map(|e| &e.kb)
    }

    pub fn selected(&self) -> usize {
        self.sel
    }

    pub fn page_name(&self) -> &'static str {
        match self.page {
            Page::Main => "status",
            Page::Wifi => "wifi",
            Page::Net(_) => "network",
            Page::Addressing => "addressing",
            Page::Keep => "keep",
            Page::Test => "test",
        }
    }

    pub fn busy(&self) -> bool {
        self.waiting.is_some()
    }

    pub fn is_loading(&self) -> bool {
        self.load.is_some() || self.scan.is_some() || !self.sources.is_empty()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|m| m.0.as_str())
    }

    pub fn labels(&self) -> Vec<String> {
        self.rows().into_iter().map(|r| r.title).collect()
    }

    pub fn values(&self) -> Vec<(String, String)> {
        self.rows()
            .into_iter()
            .map(|r| (r.title, r.value))
            .collect()
    }

    pub fn row_index(&self, title: &str) -> Option<usize> {
        self.rows().iter().position(|r| r.title == title)
    }

    pub fn select_row(&mut self, title: &str) -> bool {
        match self.row_index(title) {
            Some(i) => {
                self.sel = i;
                true
            }
            None => false,
        }
    }

    pub fn keep_left(&self) -> f32 {
        self.keep_left
    }

    pub fn set_field(&mut self, index: usize, text: &str) {
        if let Some(f) = self.fields.get_mut(index) {
            *f = text.to_string();
        }
    }

    pub fn set_static_mode(&mut self, on: bool) {
        self.mode_static = on;
    }

    fn reload(&mut self) {
        let b = self.backend.clone();
        let state = self.state.clone();
        self.load = Some((
            Job::spawn(Duration::from_secs(20), move |_| {
                let snap = b.snapshot();
                let checks = match &snap {
                    Ok(s) => run_checks(&state, s, |a| b.tcp(a)),
                    Err(_) => Vec::new(),
                };
                Loaded { snap, checks }
            }),
            0.0,
        ));
    }

    fn reload_scan(&mut self) {
        let b = self.backend.clone();
        self.scan = Some((Job::spawn(Duration::from_secs(10), move |_| b.scan()), 0.0));
    }

    fn start_test(&mut self, env: &Env) {
        self.checks.clear();
        self.reload();
        self.source_rows.clear();
        self.sources.clear();
        for e in env.data.registry.configured() {
            let name = env.data.registry.badge(&e.id);
            if e.enabled {
                self.source_rows.push((e.id.clone(), None));
                self.sources
                    .push((e.id.clone(), env.data.source_state_job(e.id.clone())));
            } else {
                self.source_rows
                    .push((name, Some((SourceState::Disabled, None))));
            }
        }
    }

    fn send(&mut self, req: Request, secret: Option<&str>, what: &str) {
        match self.backend.send(&req, secret) {
            Ok(id) => {
                self.waiting = Some(Wait {
                    id,
                    what: what.into(),
                    age: 0.0,
                });
                self.message = None;
            }
            Err(e) => self.message = Some((e, true)),
        }
    }

    fn on_reply(&mut self, r: Reply) {
        let mine = self.waiting.as_ref().is_some_and(|w| w.id == r.id)
            || matches!(r.event, Event::Confirmed | Event::Reverted) && self.page == Page::Keep;
        if mine {
            self.waiting = None;
        }
        match r.event {
            Event::Done => {
                self.message = Some((r.message, false));
                if matches!(self.page, Page::Net(_)) {
                    self.page = Page::Wifi;
                    self.sel = 0;
                }
                self.reload();
                self.reload_scan();
            }
            Event::Failed => {
                if self.page == Page::Keep {
                    self.page = Page::Addressing;
                }
                self.message = Some((r.message, true));
            }
            Event::Pending => {
                self.page = Page::Keep;
                self.keep_left = r.revert_secs as f32;
                self.sel = 0;
                self.message = None;
            }
            Event::Confirmed | Event::Reverted => {
                if self.page == Page::Keep {
                    self.page = Page::Addressing;
                    self.sel = 0;
                }
                self.message = Some((r.message, r.event == Event::Reverted));
                self.reload();
            }
        }
    }

    pub fn step(&mut self, dt: f32, env: &Env, state: &NetworkState) {
        self.t += dt;
        self.appear.step(dt);
        if self.state != *state {
            self.state = state.clone();
            if self.waiting.is_none() {
                self.reload();
            }
        }
        for r in self.backend.poll() {
            self.on_reply(r);
        }
        if let Some(w) = &mut self.waiting {
            w.age += dt;
            if w.age > WAIT_LIMIT {
                let what = w.what.clone();
                self.waiting = None;
                self.message = Some((
                    format!("{what} did not finish, the network service did not answer"),
                    true,
                ));
            }
        }
        if self.page == Page::Keep {
            self.keep_left -= dt;
            if self.keep_left < -8.0 {
                self.page = Page::Addressing;
                self.message = Some(("The settings went back to the old ones".into(), true));
                self.reload();
            }
        }
        self.poll_jobs(dt);
        let _ = env;
        self.clamp_sel();
        if let Some(e) = &self.entry {
            let f = e.kb.focus();
            if self.last_key_focus != Some(f) {
                self.keys.moved_to(Focus { row: f.0, col: f.1 });
                self.keys.sync(e.kb.grid(), self.last_key_focus.is_none());
                self.last_key_focus = Some(f);
            }
        } else {
            self.last_key_focus = None;
        }
        self.keys.step(dt, env.settings.reduced);
    }

    fn poll_jobs(&mut self, dt: f32) {
        if let Some((job, age)) = &mut self.load {
            *age += dt;
            match job.poll() {
                Some(l) => {
                    self.load = None;
                    match l.snap {
                        Ok(s) => {
                            if self.fields[0].is_empty()
                                && let Some(i) = s.active()
                                && let Some((a, p)) = i.addr
                            {
                                self.fields[0] = a.to_string();
                                self.fields[1] = p.to_string();
                                self.fields[2] =
                                    i.gateway.map(|g| g.to_string()).unwrap_or_default();
                                self.fields[3] =
                                    i.dns.first().map(|d| d.to_string()).unwrap_or_default();
                                self.fields[4] =
                                    i.dns.get(1).map(|d| d.to_string()).unwrap_or_default();
                            }
                            self.snap = Some(s);
                            self.checks = l.checks;
                        }
                        Err(e) => {
                            self.message = Some((e, true));
                            self.checks.clear();
                        }
                    }
                }
                None if *age > LOAD_LIMIT => {
                    self.load = None;
                    self.message = Some(("The network details did not load in time".into(), true));
                }
                None => {}
            }
        }
        if let Some((job, age)) = &mut self.scan {
            *age += dt;
            match job.poll() {
                Some(Ok(list)) => {
                    self.scan = None;
                    self.aps = list;
                }
                Some(Err(e)) => {
                    self.scan = None;
                    self.message = Some((e, true));
                }
                None if *age > LOAD_LIMIT => {
                    self.scan = None;
                    self.message = Some(("The Wi-Fi scan did not finish in time".into(), true));
                }
                None => {}
            }
        }
        if let Some(left) = &mut self.rescan_in {
            *left -= dt;
            if *left <= 0.0 {
                self.rescan_in = None;
                self.reload_scan();
            }
        }
        let mut done = Vec::new();
        for (i, (_, job)) in self.sources.iter_mut().enumerate() {
            if let Some(r) = job.poll() {
                done.push((i, r));
            }
        }
        for (i, r) in done.into_iter().rev() {
            let (id, _) = self.sources.remove(i);
            if let Some(slot) = self.source_rows.iter_mut().find(|(n, _)| *n == id) {
                slot.1 = Some(r);
            }
        }
    }

    fn rows(&self) -> Vec<Row> {
        match &self.page {
            Page::Main => self.main_rows(),
            Page::Wifi => self.wifi_rows(),
            Page::Net(ap) => self.net_rows(ap),
            Page::Addressing => self.addr_rows(),
            Page::Keep => vec![
                row(
                    "Keep these settings",
                    "",
                    "Press this to keep the new address",
                    Act::Keep,
                ),
                row(
                    "Go back to the old settings",
                    "",
                    "Restores the previous address now",
                    Act::RevertNow,
                ),
            ],
            Page::Test => self.test_rows(),
        }
    }

    fn main_rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        if let Some(s) = &self.snap {
            for i in &s.ifaces {
                let mut detail = i.address_text();
                if let Some(g) = i.gateway {
                    detail.push_str(&format!(" via {g}"));
                }
                if !i.dns.is_empty() {
                    let d: Vec<String> = i.dns.iter().map(|d| d.to_string()).collect();
                    detail.push_str(&format!(", DNS {}", d.join(" ")));
                }
                if !i.mac.is_empty() {
                    detail.push_str(&format!(", {}", i.mac));
                }
                out.push(info(
                    &format!("{} {}", i.kind.label(), i.name),
                    &i.link_text(),
                    &detail,
                    false,
                ));
            }
        } else if self.load.is_some() {
            out.push(info("Reading the network", "", "", false));
        }
        let reach = internet_line(&self.checks);
        out.push(match (&reach, self.checks.is_empty()) {
            (Some(l), _) => info(
                "Internet reachable",
                "Yes",
                &format!("{l}, checked on port 53"),
                false,
            ),
            (None, true) => info(
                "Internet reachable",
                "Not checked",
                "Checks the router and its name server on port 53",
                false,
            ),
            (None, false) => info(
                "Internet reachable",
                "No",
                "The router or its name server did not answer on port 53",
                true,
            ),
        });
        out.push(row(
            "Wi-Fi",
            "",
            "Join, forget or disconnect a network",
            Act::OpenWifi,
        ));
        out.push(row(
            "Addressing",
            "",
            "Automatic or a fixed address",
            Act::OpenAddr,
        ));
        let host = self
            .snap
            .as_ref()
            .map(|s| s.hostname.clone())
            .unwrap_or_default();
        out.push(row(
            "Device name",
            &host,
            "The name of this box on the network",
            Act::OpenHost,
        ));
        out.push(row(
            "Test connection",
            "",
            "Link, address, router, name server and sources",
            Act::OpenTest,
        ));
        out.push(row("Back", "", "", Act::Close));
        out
    }

    fn wifi_rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for (i, a) in self.aps.iter().enumerate() {
            let value = if a.in_use {
                "Connected".to_string()
            } else if a.saved {
                "Saved".to_string()
            } else {
                format!("{}%", a.signal)
            };
            let lock = if a.secured { "Secured" } else { "Open" };
            out.push(row(
                &a.ssid,
                &value,
                &format!("{lock}, signal {}%", a.signal),
                Act::Pick(i),
            ));
        }
        if self.aps.is_empty() {
            let text = if self.scan.is_some() {
                "Looking for networks"
            } else {
                "No networks found"
            };
            out.push(info(text, "", "", false));
        }
        out.push(row("Scan again", "", "", Act::Rescan));
        out.push(row(
            "Hidden network",
            "",
            "Type the name of a network that is not listed",
            Act::Hidden,
        ));
        out.push(row("Back", "", "", Act::Back));
        out
    }

    fn net_rows(&self, ap: &WifiAp) -> Vec<Row> {
        let mut out = Vec::new();
        if ap.in_use {
            out.push(row("Disconnect", "", "Leave this network", Act::Disconnect));
        } else {
            out.push(row("Connect", "", "Use the saved password", Act::Connect));
        }
        if ap.saved {
            out.push(row("Forget", "", "Remove the saved password", Act::Forget));
        }
        out.push(row("Back", "", "", Act::Back));
        out
    }

    fn addr_rows(&self) -> Vec<Row> {
        let mut out = vec![row(
            "Mode",
            if self.mode_static {
                "Manual"
            } else {
                "Automatic"
            },
            "Press to switch between automatic (DHCP) and manual",
            Act::ToggleMode,
        )];
        if self.mode_static {
            for (i, label) in FIELD_LABELS.iter().enumerate() {
                out.push(row(label, &self.fields[i], "", Act::Field(i)));
            }
        }
        out.push(row(
            "Apply",
            "",
            "You get 20 seconds to keep the change",
            Act::Apply,
        ));
        out.push(row("Back", "", "", Act::Back));
        out
    }

    fn test_rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for c in &self.checks {
            out.push(Row {
                title: c.label.clone(),
                value: if c.ok { "OK" } else { "Failed" }.into(),
                detail: c.detail.clone(),
                error: !c.ok,
                act: None,
            });
        }
        if self.load.is_some() {
            out.push(info("Checking the link", "", "", false));
        }
        for (name, res) in &self.source_rows {
            out.push(match res {
                None => info(name, "Checking", "", false),
                Some((SourceState::Connected, _)) => info(name, "OK", "Source answered", false),
                Some((SourceState::Disabled, _)) => {
                    info(name, "Off", "Source is switched off", false)
                }
                Some((SourceState::SignedOut, _)) => info(name, "Failed", "Signed out", true),
                Some((SourceState::Unreachable, e)) => {
                    let err = e.clone().unwrap_or(ProviderError::Offline);
                    info(
                        name,
                        "Failed",
                        &failure_text(self.state.status(), &err, None),
                        true,
                    )
                }
                Some((SourceState::Checking, _)) => info(name, "Checking", "", false),
            });
        }
        out.push(row("Test again", "", "", Act::OpenTest));
        out.push(row("Back", "", "", Act::Back));
        out
    }

    fn first_actionable(&self) -> usize {
        self.rows()
            .iter()
            .position(|r| r.act.is_some())
            .unwrap_or(0)
    }

    fn clamp_sel(&mut self) {
        let rows = self.rows();
        if rows.is_empty() {
            self.sel = 0;
            return;
        }
        self.sel = self.sel.min(rows.len() - 1);
        if rows[self.sel].act.is_none()
            && let Some(i) = rows.iter().position(|r| r.act.is_some())
        {
            self.sel = i;
        }
    }

    fn move_sel(&mut self, down: bool) {
        let rows = self.rows();
        let mut i = self.sel as i32;
        loop {
            i += if down { 1 } else { -1 };
            if i < 0 || i as usize >= rows.len() {
                return;
            }
            if rows[i as usize].act.is_some() {
                self.sel = i as usize;
                return;
            }
        }
    }

    pub fn press(&mut self, key: Key, env: &Env) {
        if let Some(e) = &mut self.entry {
            match e.kb.press(key) {
                KeyOutcome::Done => self.entry_done(),
                KeyOutcome::Back => self.entry = None,
                KeyOutcome::None => {}
            }
            return;
        }
        match key {
            Key::Up => self.move_sel(false),
            Key::Down => self.move_sel(true),
            Key::Back => self.back(),
            Key::Select => self.select(env),
            _ => {}
        }
    }

    pub fn nav(&mut self, n: Nav) {
        if let Some(e) = &mut self.entry {
            e.kb.navigate(n);
        }
    }

    pub fn focus_at(&mut self, row: usize, col: usize) -> bool {
        if let Some(e) = &mut self.entry {
            return e.kb.focus_cell(row, col);
        }
        let rows = self.rows();
        if rows.get(row).is_some_and(|r| r.act.is_some()) {
            self.sel = row;
            return true;
        }
        false
    }

    pub fn type_char(&mut self, c: char) {
        if let Some(e) = &mut self.entry {
            e.kb.type_char(c);
        }
    }

    pub fn backspace(&mut self) {
        if let Some(e) = &mut self.entry {
            e.kb.backspace();
        }
    }

    pub fn edit(&mut self, ed: Edit) {
        if let Some(e) = &mut self.entry {
            e.kb.edit(ed);
        }
    }

    pub fn submit(&mut self) {
        if self.entry.is_some() {
            self.entry_done();
        }
    }

    fn back(&mut self) {
        if self.waiting.is_some() {
            return;
        }
        self.message = None;
        match self.page {
            Page::Main => self.closed = true,
            Page::Net(_) => {
                self.page = Page::Wifi;
                self.sel = 0;
            }
            Page::Keep => self.send(Request::Revert, None, "Going back"),
            _ => {
                self.page = Page::Main;
                self.sel = self.first_actionable();
                self.first = 0;
            }
        }
    }

    fn go(&mut self, page: Page) {
        self.page = page;
        self.message = None;
        self.first = 0;
        self.sel = self.first_actionable();
    }

    fn open_entry(&mut self, kind: EntryKind) {
        let (kb, notice) = match &kind {
            EntryKind::Password { .. } => (Keyboard::new(true, "Join"), None),
            EntryKind::HiddenName => (Keyboard::new(false, "Next"), None),
            EntryKind::Field(i) => (
                Keyboard::new(false, "Done").with_text(&self.fields[*i]),
                None,
            ),
            EntryKind::Hostname => {
                let host = self
                    .snap
                    .as_ref()
                    .map(|s| s.hostname.clone())
                    .unwrap_or_default();
                (Keyboard::new(false, "Save").with_text(&host), None)
            }
        };
        self.entry = Some(Entry { kind, kb, notice });
    }

    fn entry_done(&mut self) {
        let Some(e) = self.entry.take() else { return };
        let text = e.kb.text().to_string();
        match e.kind.clone() {
            EntryKind::Password { ssid, hidden } => {
                let secret = (!text.is_empty()).then_some(text.clone());
                if let Some(s) = &secret
                    && let Err(why) = netctl::valid_secret(s)
                {
                    self.entry = Some(Entry {
                        notice: Some(why.to_string()),
                        ..e
                    });
                    return;
                }
                self.send(
                    Request::WifiConnect { ssid, hidden },
                    secret.as_deref(),
                    "Joining the network",
                );
            }
            EntryKind::HiddenName => match netctl::valid_ssid(&text) {
                Ok(()) => self.open_entry(EntryKind::Password {
                    ssid: text,
                    hidden: true,
                }),
                Err(_) => {
                    self.entry = Some(Entry {
                        notice: Some("That name cannot be used".into()),
                        ..e
                    });
                }
            },
            EntryKind::Field(i) => self.fields[i] = text.trim().to_string(),
            EntryKind::Hostname => match netctl::valid_hostname(&text) {
                Ok(()) => self.send(Request::SetHostname(text), None, "Changing the name"),
                Err(why) => {
                    self.entry = Some(Entry {
                        notice: Some(why.to_string()),
                        ..e
                    });
                }
            },
        }
    }

    fn apply_addressing(&mut self) {
        if !self.mode_static {
            self.send(Request::SetIpDhcp, None, "Changing the address");
            return;
        }
        let f = self.fields.clone();
        match StaticIp::from_fields(&f[0], &f[1], &f[2], &f[3], &f[4]) {
            Ok(s) => self.send(Request::SetIpStatic(s), None, "Changing the address"),
            Err(why) => self.message = Some((why, true)),
        }
    }

    fn select(&mut self, env: &Env) {
        if self.waiting.is_some() {
            return;
        }
        let rows = self.rows();
        let Some(act) = rows.get(self.sel).and_then(|r| r.act.clone()) else {
            return;
        };
        match act {
            Act::OpenWifi => {
                self.go(Page::Wifi);
                self.send_quiet_rescan();
                self.reload_scan();
            }
            Act::OpenAddr => {
                self.mode_static = self
                    .snap
                    .as_ref()
                    .and_then(|s| s.active())
                    .is_some_and(|_| false);
                self.go(Page::Addressing);
            }
            Act::OpenHost => self.open_entry(EntryKind::Hostname),
            Act::OpenTest => {
                self.go(Page::Test);
                self.start_test(env);
            }
            Act::Close => self.closed = true,
            Act::Back => self.back(),
            Act::Rescan => {
                self.send_quiet_rescan();
                self.reload_scan();
            }
            Act::Pick(i) => self.pick(i),
            Act::Hidden => self.open_entry(EntryKind::HiddenName),
            Act::Connect => {
                if let Page::Net(ap) = self.page.clone() {
                    self.send(
                        Request::WifiConnect {
                            ssid: ap.ssid,
                            hidden: false,
                        },
                        None,
                        "Joining the network",
                    );
                }
            }
            Act::Disconnect => self.send(Request::WifiDisconnect, None, "Disconnecting"),
            Act::Forget => {
                if let Page::Net(ap) = self.page.clone() {
                    self.send(Request::WifiForget(ap.ssid), None, "Forgetting the network");
                }
            }
            Act::ToggleMode => self.mode_static = !self.mode_static,
            Act::Field(i) => self.open_entry(EntryKind::Field(i)),
            Act::Apply => self.apply_addressing(),
            Act::Keep => self.send(Request::Confirm, None, "Keeping the settings"),
            Act::RevertNow => self.send(Request::Revert, None, "Going back"),
        }
    }

    fn send_quiet_rescan(&mut self) {
        let _ = self.backend.send(&Request::WifiRescan, None);
        self.rescan_in = Some(RESCAN_DELAY);
    }

    fn pick(&mut self, i: usize) {
        let Some(ap) = self.aps.get(i).cloned() else {
            return;
        };
        if ap.saved || ap.in_use {
            self.go(Page::Net(ap));
        } else if ap.secured {
            self.open_entry(EntryKind::Password {
                ssid: ap.ssid,
                hidden: false,
            });
        } else {
            self.send(
                Request::WifiConnect {
                    ssid: ap.ssid,
                    hidden: false,
                },
                None,
                "Joining the network",
            );
        }
    }

    fn heading(&self) -> (String, String) {
        match &self.page {
            Page::Main => ("Network".into(), summary(&self.state, self.snap.as_ref())),
            Page::Wifi => ("Wi-Fi".into(), "Pick a network".into()),
            Page::Net(ap) => (ap.ssid.clone(), "Saved network".into()),
            Page::Addressing => (
                "Addressing".into(),
                "Changes can lock you out, so you get 20 seconds to keep them".into(),
            ),
            Page::Keep => (
                "Keep these settings?".into(),
                format!(
                    "Going back to the old settings in {} seconds",
                    self.keep_left.max(0.0).ceil() as u32
                ),
            ),
            Page::Test => (
                "Test connection".into(),
                summary(&self.state, self.snap.as_ref()),
            ),
        }
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        p.gradient(lay.full, 0.0, INK, Color::hex(0x161f33), 160.0);
        p.radial(
            Rect::new(-200.0, 200.0, 1500.0, 1100.0),
            0.0,
            Color::hex(0x2f6b7a).alpha(0.26),
            Color::hex(0x2f6b7a).alpha(0.0),
        );
        p.snapshot_backdrop();
        self.hits.begin();
        let e = self.appear.value();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 36.0);
        ui::clock(p, &st.wall, &lay);
        if let Some(entry) = &self.entry {
            let (title, line, color) = self.entry_text(entry);
            osk::paint_entry(
                st,
                p,
                &mut self.hits,
                &lay,
                &osk::EntryPaint {
                    kb: &entry.kb,
                    keys: &self.keys,
                    time: self.t,
                    reduced: env.settings.reduced,
                    title: &title,
                    line: &line,
                    line_color: color,
                },
            );
        } else {
            self.paint_list(p, env);
        }
        p.pop_transform();
        p.pop_alpha();
    }

    fn entry_text(&self, e: &Entry) -> (String, String, Color) {
        let (title, line) = match &e.kind {
            EntryKind::Password { ssid, hidden } => (
                format!("Password for {ssid}"),
                if *hidden {
                    "Leave it empty for an open network".to_string()
                } else {
                    "Use Show to check what you typed".to_string()
                },
            ),
            EntryKind::HiddenName => ("Network name".into(), "Type the name exactly".into()),
            EntryKind::Field(i) => (
                FIELD_LABELS[*i].to_string(),
                "For example 192.168.1.50".to_string(),
            ),
            EntryKind::Hostname => (
                "Device name".into(),
                "Letters, digits and hyphens, 1 to 63 characters".into(),
            ),
        };
        match &e.notice {
            Some(n) => (title, n.clone(), Color::hex(ERROR)),
            None => (title, line, txt(0.7)),
        }
    }

    fn paint_list(&mut self, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w().min(1500.0);
        let (title, sub) = self.heading();
        p.text(
            x,
            130.0 + dy,
            &title,
            TextStyle::new(52.0, 700, txt(1.0)).width(w).lines(1),
        );
        p.text(
            x,
            198.0 + dy,
            &sub,
            TextStyle::new(28.0, 400, txt(0.7)).width(w).lines(1),
        );
        let mut top = 262.0 + dy;
        let status = self.status_line();
        if let Some((text, bad)) = status {
            let panel = Rect::new(x, top, w, 68.0);
            ui::glass(p, panel, 30.0, 0.3);
            let c = if bad { Color::hex(ERROR) } else { txt(0.9) };
            p.text(
                x + 40.0,
                top + 16.0,
                &text,
                TextStyle::new(28.0, 500, c).width(w - 80.0).lines(1),
            );
            top += 84.0;
        }
        let rows = self.rows();
        let room = lay.h - top - 110.0;
        self.visible = ((room / ROW_PITCH).floor() as usize).clamp(3, 14);
        let sel = self.sel.min(rows.len().saturating_sub(1));
        if sel < self.first {
            self.first = sel;
        }
        if sel >= self.first + self.visible {
            self.first = sel + 1 - self.visible;
        }
        let shown = rows.len().min(self.visible);
        let panel = Rect::new(x, top, w, shown as f32 * ROW_PITCH + 12.0);
        ui::glass(p, panel, 40.0, 0.25);
        p.push_clip(panel);
        for (n, r) in rows.iter().enumerate().skip(self.first).take(self.visible) {
            let y = panel.y + 12.0 + (n - self.first) as f32 * ROW_PITCH;
            let rect = Rect::new(panel.x + 12.0, y, panel.w - 24.0, ROW_H);
            let focused = n == sel && r.act.is_some();
            if r.act.is_some() {
                self.hits.item(rect, Some(panel), n, 0);
            }
            if focused {
                if !env.settings.reduced {
                    p.glow(rect, 36.0, 40.0, paper(0.22));
                }
                p.fill(rect, 36.0, paper(0.96));
                if ui::high_contrast() {
                    p.ring(rect.inflate(5.0), 40.0, 5.0, Color::WHITE);
                }
            }
            let main = if focused { INK } else { txt(0.92) };
            let dim = if r.error {
                if focused {
                    Color::hex(0xb02a1a)
                } else {
                    Color::hex(ERROR)
                }
            } else if focused {
                INK.alpha(0.7)
            } else {
                txt(0.6)
            };
            let tx = rect.x + 36.0;
            let value_w = if r.value.is_empty() { 0.0 } else { 360.0 };
            let text_w = (rect.right() - tx - 36.0 - value_w - 24.0).max(160.0);
            let two = !r.detail.is_empty();
            let ty = if two {
                y + 10.0
            } else {
                y + (ROW_H - 34.0 * 1.25) * 0.5
            };
            p.text(
                tx,
                ty,
                &r.title,
                TextStyle::new(34.0, 700, main).width(text_w).lines(1),
            );
            if two {
                p.text(
                    tx,
                    y + 54.0,
                    &r.detail,
                    TextStyle::new(24.0, 400, dim).width(text_w).lines(1),
                );
            }
            if !r.value.is_empty() {
                let vc = if r.error && r.act.is_none() {
                    Color::hex(ERROR)
                } else {
                    main
                };
                p.text(
                    rect.right() - 36.0 - value_w,
                    y + (ROW_H - 30.0 * 1.25) * 0.5,
                    &r.value,
                    TextStyle::new(30.0, 700, vc)
                        .width(value_w)
                        .align(TextAlign::Right)
                        .lines(1),
                );
            }
        }
        p.pop_clip();
    }

    fn status_line(&self) -> Option<(String, bool)> {
        if let Some(w) = &self.waiting {
            let dots = ".".repeat(1 + (self.t * 2.0) as usize % 3);
            return Some((format!("{}{dots}", w.what), false));
        }
        self.message.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_have_distinct_pages() {
        assert_ne!(Page::Main, Page::Wifi);
    }
}
