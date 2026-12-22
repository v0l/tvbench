mod actions;
mod paint;
mod rows;

use std::sync::Arc;
use std::time::Duration;

use glass_bench_render::Painter;
use glass_bench_core::focus::{Focus, Key, Nav};
use glass_bench_core::geom::{Color, Rect};
use glass_bench_core::motion::{Tween, curve, time};
use tv_core::netctl::{self, Event, Reply, Request, StaticIp};
use tv_core::netstatus::{
    Check, NetBackend, NetSnapshot, WifiAp, internet_line, run_checks, summary,
};
use tv_core::network::{NetworkState, network_failure_text};
use tv_core::provider::ProviderError;
use glass_bench_core::keyboard::Keyboard;
use glass_bench_core::keyboard::Outcome as KeyOutcome;
use glass_bench_core::text_field::{Edit, TextField};

use crate::app::Env;
use crate::jobs::Job;
use crate::osk;
use crate::stage::Stage;
use crate::ui::{self, txt};
use crate::view_settings::SourceState;
use glass_bench_core::router::Hits;

const ROW_PITCH: f32 = 104.0;
use crate::theme::Hue;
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
    flow: crate::flow_list::FlowList,
    head: crate::page_head::PageHead,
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
            hits: crate::ui::hits(),
            flow: crate::flow_list::FlowList::new(),
            head: crate::page_head::PageHead::new(),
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
        self.hits.step_rows(dt);
        self.flow.step(dt);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_have_distinct_pages() {
        assert_ne!(Page::Main, Page::Wifi);
    }
}
