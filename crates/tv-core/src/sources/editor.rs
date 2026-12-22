use std::sync::Arc;

use super::connect::{Account, Connector, Found, Library, Report, Sweep, list_folders};
use super::manage::{Book, credential_of, values_of};
use super::spec::{ConfigSpec, Field, FieldKind, SignIn, Store, Values, auto_id};
use crate::registry::ProviderEntry;
use crate::setup::{ApiError, QuickConnectState, Ticket};
use glass_bench_core::focus::{Jump, Key, Nav};
use glass_bench_core::keyboard::Keyboard;
use glass_bench_core::keyboard::Outcome as KeyOutcome;
use glass_bench_core::text_field::Edit;

pub const POLL_SECS: f32 = 2.0;
pub const POLL_FAILURES_ALLOWED: u32 = 3;
pub const SUMMARY_LINES: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeChoice {
    pub kind: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detected {
    pub kind: &'static str,
    pub kind_title: &'static str,
    pub icon: &'static str,
    pub found: Found,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    pub kind: &'static str,
    pub title: &'static str,
    pub answered: usize,
    pub offered: usize,
    pub rejected: Vec<String>,
    pub routes: Vec<String>,
    pub listed: Vec<String>,
    pub error: Option<String>,
}

impl Search {
    pub fn lines(&self) -> Vec<String> {
        if let Some(e) = &self.error {
            return vec![format!("{}: {e}", self.title)];
        }
        let mut out = vec![format!(
            "{}: {} answered, {} offered, {} rejected",
            self.title,
            self.answered,
            self.offered,
            self.rejected.len()
        )];
        out.extend(self.listed.iter().map(|r| format!("  {r}")));
        out.extend(self.rejected.iter().map(|r| format!("  {r}")));
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickItem {
    Detected(usize),
    Address,
    Type(usize),
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Add,
    Edit,
}

#[derive(Clone, Debug)]
pub enum Stage {
    Pick {
        selected: usize,
    },
    Form {
        selected: usize,
    },
    Keyboard {
        key: &'static str,
        keyboard: Box<Keyboard>,
        notice: Option<String>,
    },
    Folder {
        key: &'static str,
        path: String,
        entries: Vec<String>,
        selected: usize,
        notice: Option<String>,
    },
    Working {
        what: String,
    },
    QuickConnect {
        code: Option<String>,
        selected: usize,
    },
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestState {
    Idle,
    Running,
    Passed(Report),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Field(&'static str),
    SignIn,
    QuickConnect,
    SignOut,
    Test,
    Library(usize),
    Account,
    Action(&'static str),
    Reset,
    Save,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowView {
    pub row: Row,
    pub label: String,
    pub value: String,
    pub help: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Task {
    Test,
    Detect,
    Probe { host: String },
    SignIn { user: String, password: String },
    QuickConnectStart,
    QuickConnectPoll { secret: String },
    QuickConnectFinish { secret: String },
    Libraries,
    Action { key: &'static str },
}

#[derive(Clone, Debug)]
pub struct Effect {
    pub id: u64,
    pub kind: &'static str,
    pub values: Values,
    pub credential: Option<String>,
    pub task: Task,
}

#[derive(Clone, Debug)]
pub enum Reply {
    Tested(Result<Report, String>),
    Detected(Result<Vec<Found>, String>),
    Swept(Result<Sweep, String>),
    Probed(Result<Sweep, String>),
    SignedIn(Result<Account, ApiError>),
    QuickConnectStarted(Result<Ticket, ApiError>),
    QuickConnectPolled(Result<QuickConnectState, ApiError>),
    Libraries(Result<Vec<Library>, String>),
    Acted(Result<String, String>),
}

#[derive(Clone, Debug)]
pub enum Event {
    Key(Key),
    Back,
    Text(char),
    Backspace,
    Edit(Edit),
    Submit,
    Highlight(usize),
    FocusCell(usize, usize),
    Nav(Nav),
    Tick(f32),
    Reply { id: u64, reply: Reply },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Saved { id: String },
    Scan { id: String },
    Skipped,
    Cancelled,
}

pub struct Editor {
    pub mode: Mode,
    pub stage: Stage,
    pub spec: Option<ConfigSpec>,
    pub values: Values,
    pub errors: Vec<(String, String)>,
    pub test: TestState,
    pub libraries: Vec<Library>,
    pub notice: Option<String>,
    pub outcome: Option<Outcome>,
    pub edit_id: Option<String>,
    pub signed_in: Option<String>,
    pub saved_credential: bool,
    pub reload: bool,
    restart_pending: bool,
    choices: Vec<TypeChoice>,
    specs: Vec<ConfigSpec>,
    connectors: Vec<(&'static str, Arc<dyn Connector>)>,
    book: Book,
    next_id: u64,
    pending: Option<u64>,
    secret: Option<String>,
    poll_clock: f32,
    poll_failures: u32,
    existing_ids: Vec<String>,
    probing: Vec<(u64, &'static str)>,
    probe_host: String,
    probe_before: usize,
    probe_notes: Vec<String>,
    skip_card: bool,
    guided: bool,
    detected: Vec<Detected>,
    searches: Vec<Search>,
    detecting: Vec<(u64, &'static str)>,
    pick_columns: usize,
}

impl Editor {
    pub fn add(
        specs: Vec<ConfigSpec>,
        connectors: Vec<(&'static str, Arc<dyn Connector>)>,
        book: Book,
    ) -> Editor {
        let choices = specs
            .iter()
            .filter(|s| s.listed)
            .map(|s| TypeChoice {
                kind: s.kind,
                title: s.title,
                description: s.description,
                icon: s.icon,
            })
            .collect();
        let existing_ids = book
            .config()
            .map(|c| c.providers.iter().map(|p| p.id.clone()).collect())
            .unwrap_or_default();
        Editor {
            mode: Mode::Add,
            stage: Stage::Pick { selected: 0 },
            spec: None,
            values: Values::new(),
            errors: Vec::new(),
            test: TestState::Idle,
            libraries: Vec::new(),
            notice: None,
            outcome: None,
            edit_id: None,
            signed_in: None,
            saved_credential: false,
            reload: false,
            restart_pending: false,
            choices,
            specs,
            connectors,
            book,
            next_id: 1,
            pending: None,
            secret: None,
            poll_clock: 0.0,
            poll_failures: 0,
            existing_ids,
            probing: Vec::new(),
            probe_host: String::new(),
            probe_before: 0,
            probe_notes: Vec::new(),
            skip_card: false,
            guided: false,
            detected: Vec::new(),
            searches: Vec::new(),
            detecting: Vec::new(),
            pick_columns: 4,
        }
    }

    pub fn with_skip_card(mut self) -> Editor {
        self.skip_card = true;
        self
    }

    pub fn set_pick_columns(&mut self, columns: usize) {
        self.pick_columns = columns.max(1);
    }

    pub fn pick_columns(&self) -> usize {
        self.pick_columns
    }

    pub fn detected(&self) -> &[Detected] {
        &self.detected
    }

    pub fn is_detecting(&self) -> bool {
        !self.detecting.is_empty()
    }

    pub fn searches(&self) -> &[Search] {
        &self.searches
    }

    pub fn searching_for(&self) -> Vec<&'static str> {
        let mut kinds: Vec<&'static str> = self.detecting.iter().map(|(_, k)| *k).collect();
        kinds.extend(self.searches.iter().map(|s| s.kind));
        kinds.sort_unstable();
        kinds
    }

    pub fn search_status(&self) -> String {
        format!(
            "Searching... found {} of {}",
            self.detected.len(),
            self.search_titles().join(", ")
        )
    }

    pub fn search_summary(&self) -> Vec<String> {
        let mut out: Vec<String> = self.searches.iter().flat_map(Search::lines).collect();
        out.truncate(SUMMARY_LINES);
        out
    }

    pub fn search_titles(&self) -> Vec<&'static str> {
        self.specs
            .iter()
            .filter(|s| s.listed && s.discovery)
            .map(|s| s.title)
            .collect()
    }

    pub fn can_probe(&self) -> bool {
        !self.probe_kinds().is_empty()
    }

    fn probe_kinds(&self) -> Vec<&'static str> {
        self.specs
            .iter()
            .filter(|s| s.listed && s.discovery)
            .map(|s| s.kind)
            .collect()
    }

    pub fn pick_items(&self) -> Vec<PickItem> {
        let mut v: Vec<PickItem> = (0..self.detected.len()).map(PickItem::Detected).collect();
        if self.can_probe() {
            v.push(PickItem::Address);
        }
        v.extend((0..self.choices.len()).map(PickItem::Type));
        if self.skip_card {
            v.push(PickItem::Skip);
        }
        v
    }

    pub fn detect(&mut self) -> Vec<Effect> {
        let kinds: Vec<&'static str> = self
            .specs
            .iter()
            .filter(|s| s.listed && s.discovery)
            .map(|s| s.kind)
            .collect();
        let mut out = Vec::new();
        for kind in kinds {
            let id = self.next_id;
            self.next_id += 1;
            self.detecting.push((id, kind));
            out.push(Effect {
                id,
                kind,
                values: Values::new(),
                credential: None,
                task: Task::Detect,
            });
        }
        out
    }

    pub fn offer_detected(&mut self, kind: &'static str, found: Vec<Found>) {
        self.take_detected(kind, found);
    }

    fn take_sweep(&mut self, kind: &'static str, result: Result<Sweep, String>) {
        let title = self
            .specs
            .iter()
            .find(|s| s.kind == kind)
            .map(|s| s.title)
            .unwrap_or(kind);
        match result {
            Ok(sweep) => {
                let listed = sweep
                    .found
                    .iter()
                    .zip(
                        sweep
                            .found_by
                            .iter()
                            .chain(std::iter::repeat(&String::new())),
                    )
                    .filter(|(_, by)| !by.is_empty())
                    .map(|(f, by)| format!("{}: {title}, found by {by}", f.label))
                    .collect();
                self.take_detected(kind, sweep.found);
                self.searches.push(Search {
                    kind,
                    title,
                    answered: sweep.answered,
                    offered: self.detected.iter().filter(|d| d.kind == kind).count(),
                    rejected: sweep.rejected,
                    routes: sweep.routes,
                    listed,
                    error: None,
                });
            }
            Err(e) => self.searches.push(Search {
                kind,
                title,
                answered: 0,
                offered: 0,
                rejected: Vec::new(),
                routes: Vec::new(),
                listed: Vec::new(),
                error: Some(e),
            }),
        }
    }

    fn take_detected(&mut self, kind: &'static str, found: Vec<Found>) {
        let Some(spec) = self.specs.iter().find(|s| s.kind == kind).cloned() else {
            return;
        };
        let known: Vec<String> = self
            .book
            .config()
            .map(|c| c.providers.into_iter().filter_map(|p| p.url).collect())
            .unwrap_or_default();
        let before = self.detected.len();
        for f in found {
            let url = f.values.get("url").cloned().unwrap_or_default();
            let seen = self
                .detected
                .iter()
                .any(|d| d.kind == kind && d.found.values.get("url") == f.values.get("url"));
            if seen || (!url.is_empty() && known.iter().any(|k| k.trim_end_matches('/') == url)) {
                continue;
            }
            self.detected.push(Detected {
                kind,
                kind_title: spec.title,
                icon: spec.icon,
                found: f,
            });
        }
        let added = self.detected.len() - before;
        if added > 0
            && let Stage::Pick { selected } = &mut self.stage
            && *selected >= before
        {
            *selected += added;
        }
    }

    fn begin_guided(&mut self) -> Vec<Effect> {
        self.guided = true;
        let Some(spec) = self.spec.clone() else {
            return Vec::new();
        };
        if spec.has_style(SignIn::QuickConnect) && self.require_server().is_ok() {
            self.stage = Stage::QuickConnect {
                code: None,
                selected: 0,
            };
            return vec![self.issue(Task::QuickConnectStart)];
        }
        if spec.has_style(SignIn::UserPassword) {
            self.open_sign_in_user();
            return Vec::new();
        }
        if spec.sign_in.iter().all(|s| *s == SignIn::None) {
            if spec.has_scan() {
                self.guided = false;
                self.stage = Stage::Form { selected: 0 };
                self.test = TestState::Running;
                return vec![self.issue(Task::Test)];
            }
            return self.finish_guided();
        }
        self.guided = false;
        Vec::new()
    }

    fn finish_guided(&mut self) -> Vec<Effect> {
        self.stage = Stage::Working {
            what: "Checking the connection".into(),
        };
        self.test = TestState::Running;
        vec![self.issue(Task::Test)]
    }

    pub fn for_type(
        spec: ConfigSpec,
        connectors: Vec<(&'static str, Arc<dyn Connector>)>,
        book: Book,
    ) -> Editor {
        let mut e = Editor::add(vec![spec.clone()], connectors, book);
        e.choose(spec.kind);
        e
    }

    pub fn edit(
        specs: Vec<ConfigSpec>,
        connectors: Vec<(&'static str, Arc<dyn Connector>)>,
        book: Book,
        entry: &ProviderEntry,
    ) -> Option<Editor> {
        let spec = specs.iter().find(|s| s.kind == entry.kind)?.clone();
        let mut e = Editor::add(specs, connectors, book);
        e.mode = Mode::Edit;
        e.values = values_of(&spec, entry);
        e.edit_id = Some(entry.id.clone());
        e.signed_in = entry.options.get("user").cloned();
        e.saved_credential = e.book.has_credential(entry);
        e.spec = Some(spec);
        e.stage = Stage::Form { selected: 0 };
        Some(e)
    }

    pub fn types(&self) -> &[TypeChoice] {
        &self.choices
    }

    pub fn is_picking(&self) -> bool {
        matches!(self.stage, Stage::Pick { .. })
    }

    pub fn is_waiting(&self) -> bool {
        self.pending.is_some() || !self.probing.is_empty()
    }

    pub fn is_finished(&self) -> bool {
        self.outcome.is_some()
    }

    pub fn keyboard(&self) -> Option<&Keyboard> {
        match &self.stage {
            Stage::Keyboard { keyboard, .. } => Some(keyboard),
            _ => None,
        }
    }

    fn keyboard_mut(&mut self) -> Option<&mut Keyboard> {
        match &mut self.stage {
            Stage::Keyboard { keyboard, .. } => Some(keyboard),
            _ => None,
        }
    }

    pub fn selected(&self) -> usize {
        match &self.stage {
            Stage::Pick { selected }
            | Stage::Form { selected }
            | Stage::Folder { selected, .. }
            | Stage::QuickConnect { selected, .. } => *selected,
            _ => 0,
        }
    }

    fn set_selected(&mut self, i: usize) {
        match &mut self.stage {
            Stage::Pick { selected }
            | Stage::Form { selected }
            | Stage::Folder { selected, .. }
            | Stage::QuickConnect { selected, .. } => *selected = i,
            _ => {}
        }
    }

    pub fn menu_rows(&self) -> usize {
        match &self.stage {
            Stage::Pick { .. } => self.pick_items().len(),
            Stage::Form { .. } => self.rows().len(),
            Stage::Folder { entries, .. } => entries.len() + 3,
            Stage::QuickConnect { .. } => 1 + self.has_password() as usize,
            _ => 0,
        }
    }

    fn choose(&mut self, kind: &str) {
        let Some(spec) = self.specs.iter().find(|s| s.kind == kind).cloned() else {
            return;
        };
        self.values = spec.defaults();
        self.spec = Some(spec);
        self.errors.clear();
        self.notice = None;
        self.test = TestState::Idle;
        self.stage = Stage::Form { selected: 0 };
    }

    pub fn has_password(&self) -> bool {
        self.spec
            .as_ref()
            .is_some_and(|s| s.has_style(SignIn::UserPassword))
    }

    pub fn signed_in_now(&self) -> bool {
        self.signed_in.is_some() || self.saved_credential || self.credential_now().is_some()
    }

    pub fn rows(&self) -> Vec<RowView> {
        let Some(spec) = &self.spec else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let err = |k: &str| {
            self.errors
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, m)| m.clone())
        };
        let plain = |label: &str, help: &str| RowView {
            row: Row::Cancel,
            label: label.into(),
            value: String::new(),
            help: help.into(),
            error: None,
        };
        for f in &spec.fields {
            if f.internal || (f.store == Store::Id && self.mode == Mode::Edit) {
                continue;
            }
            if f.store == Store::Transient && self.is_sign_in_field(spec, f) {
                continue;
            }
            if f.store == Store::Transient && f.kind == FieldKind::Secret {
                continue;
            }
            if !f.applies(&self.values) {
                continue;
            }
            out.push(RowView {
                row: Row::Field(f.key),
                label: f.label.into(),
                value: self.display_value(f),
                help: f.help.into(),
                error: err(f.key),
            });
        }
        if spec.sign_in.iter().any(|s| *s != SignIn::None) {
            let signed = self.signed_in_now();
            if !signed && spec.has_style(SignIn::QuickConnect) {
                out.push(RowView {
                    row: Row::QuickConnect,
                    value: String::new(),
                    ..plain(
                        "Sign in with Quick Connect",
                        "Approve this box from an app that is already signed in",
                    )
                });
            }
            if !signed && spec.has_style(SignIn::UserPassword) {
                out.push(RowView {
                    row: Row::SignIn,
                    value: String::new(),
                    ..plain(
                        "Sign in with a password",
                        "Enter the user name and password of your account",
                    )
                });
            }
            if signed {
                out.push(RowView {
                    row: Row::Account,
                    value: self.signed_in.clone().unwrap_or_else(|| "Signed in".into()),
                    ..plain("Account", "The user this source is signed in as")
                });
                out.push(RowView {
                    row: Row::SignOut,
                    value: String::new(),
                    ..plain("Sign out", "Forget the saved sign in for this source")
                });
            }
        }
        if spec.libraries && !self.libraries.is_empty() {
            for (i, lib) in self.libraries.iter().enumerate() {
                out.push(RowView {
                    row: Row::Library(i),
                    label: format!("Show {} on Home", lib.name),
                    value: if self.library_hidden(&lib.name) {
                        "Hidden".into()
                    } else {
                        "Shown".into()
                    },
                    help: "Hide a library from the Home screen".into(),
                    error: None,
                });
            }
        }
        for a in spec.actions.iter().filter(|a| a.applies(&self.values)) {
            out.push(RowView {
                row: Row::Action(a.key),
                value: String::new(),
                ..plain(a.label, a.help)
            });
        }
        out.push(RowView {
            row: Row::Reset,
            value: String::new(),
            ..plain("Reset to defaults", "Put every setting back to its default")
        });
        out.push(RowView {
            row: Row::Test,
            value: match &self.test {
                TestState::Idle => String::new(),
                TestState::Running => "Testing".into(),
                TestState::Passed(_) => "Passed".into(),
                TestState::Failed(_) => "Failed".into(),
            },
            ..plain(
                "Test connection",
                "Reach the source and show what was found",
            )
        });
        out.push(RowView {
            row: Row::Save,
            value: String::new(),
            ..plain(
                if self.mode == Mode::Add {
                    "Add source"
                } else {
                    "Save changes"
                },
                "Write the settings and reload Home",
            )
        });
        out.push(RowView {
            row: Row::Cancel,
            value: String::new(),
            ..plain("Cancel", "Leave without saving")
        });
        out
    }

    fn is_sign_in_field(&self, spec: &ConfigSpec, f: &Field) -> bool {
        spec.has_style(SignIn::UserPassword) && matches!(f.key, "username" | "password")
    }

    fn display_value(&self, f: &Field) -> String {
        let v = self.values.get(f.key).cloned().unwrap_or_default();
        match f.kind {
            FieldKind::Secret => {
                if v.is_empty() {
                    String::new()
                } else {
                    "Set".into()
                }
            }
            FieldKind::Toggle => {
                if v == "true" {
                    "On".into()
                } else {
                    "Off".into()
                }
            }
            FieldKind::Choice => f.choice_label(&v),
            _ if v.is_empty() => {
                if f.store == Store::Id {
                    "Automatic".into()
                } else {
                    String::new()
                }
            }
            _ => v,
        }
    }

    fn library_hidden(&self, name: &str) -> bool {
        self.values
            .get("hidden_libraries")
            .map(|v| v.split(',').any(|n| n == name))
            .unwrap_or(false)
    }

    pub fn credential_now(&self) -> Option<String> {
        let spec = self.spec.as_ref()?;
        if let Some(c) = credential_of(spec, &self.values) {
            return Some(c);
        }
        let id = self.edit_id.as_ref()?;
        let entry = self
            .book
            .config()
            .ok()?
            .providers
            .into_iter()
            .find(|p| &p.id == id)?;
        entry
            .credentials
            .and_then(|r| self.book.credentials().get(&r))
    }

    fn issue(&mut self, task: Task) -> Effect {
        let id = self.next_id;
        self.next_id += 1;
        self.pending = Some(id);
        Effect {
            id,
            kind: self.spec.as_ref().map(|s| s.kind).unwrap_or(""),
            values: self.values.clone(),
            credential: self.credential_now(),
            task,
        }
    }

    fn cancel_pending(&mut self) {
        self.pending = None;
        self.secret = None;
        self.poll_clock = 0.0;
        self.poll_failures = 0;
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Key(k) => self.key(k),
            Event::Back => self.back(),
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
                    return self.keyboard_done();
                }
                Vec::new()
            }
            Event::Highlight(i) => {
                let max = self.menu_rows().saturating_sub(1);
                self.set_selected(i.min(max));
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
                    Nav::Tab(true) => cur + 1,
                    Nav::Tab(false) => cur - 1,
                    Nav::Jump(Jump::First | Jump::RowStart) => 0,
                    Nav::Jump(Jump::Last | Jump::RowEnd) => last,
                    Nav::Jump(Jump::PageDown) => cur + 3,
                    Nav::Jump(Jump::PageUp) => cur - 3,
                    Nav::Point(r, _) => r as i32,
                };
                self.set_selected(to.clamp(0, last) as usize);
                Vec::new()
            }
            Event::Tick(dt) => self.tick(dt),
            Event::Reply { id, reply } => {
                if let Some(at) = self.detecting.iter().position(|(d, _)| *d == id) {
                    let (_, kind) = self.detecting.remove(at);
                    match reply {
                        Reply::Detected(Ok(found)) => self.take_detected(kind, found),
                        Reply::Swept(r) => self.take_sweep(kind, r),
                        Reply::Detected(Err(e)) => self.take_sweep(kind, Err(e)),
                        _ => {}
                    }
                    return Vec::new();
                }
                if let Some(at) = self.probing.iter().position(|(d, _)| *d == id) {
                    let (_, kind) = self.probing.remove(at);
                    return self.take_probe(kind, reply);
                }
                if self.pending != Some(id) {
                    return Vec::new();
                }
                self.pending = None;
                self.reply(reply)
            }
        }
    }

    fn key(&mut self, key: Key) -> Vec<Effect> {
        if let Some(kb) = self.keyboard_mut() {
            return match kb.press(key) {
                KeyOutcome::Done => self.keyboard_done(),
                KeyOutcome::Back => self.back(),
                KeyOutcome::None => Vec::new(),
            };
        }
        if self.is_picking() {
            self.pick_move(key);
            if matches!(key, Key::Select) {
                return self.select();
            }
            return Vec::new();
        }
        match key {
            Key::Up => {
                let s = self.selected();
                self.set_selected(s.saturating_sub(1));
                Vec::new()
            }
            Key::Down => {
                let s = self.selected();
                let max = self.menu_rows().saturating_sub(1);
                self.set_selected((s + 1).min(max));
                Vec::new()
            }
            Key::Left | Key::Right => self.nudge(key == Key::Right),
            Key::Select => self.select(),
            _ => Vec::new(),
        }
    }

    fn pick_move(&mut self, key: Key) {
        let total = self.pick_items().len();
        let Stage::Pick { selected } = self.stage else {
            return;
        };
        if total == 0 {
            return;
        }
        let d = self.detected.len();
        let t = total - d;
        let cols = self.pick_columns.max(1);
        let to = match key {
            Key::Left => selected.saturating_sub(1),
            Key::Right => (selected + 1).min(total - 1),
            Key::Down if selected < d => {
                if selected + cols < d {
                    selected + cols
                } else if t > 0 {
                    d + (selected % cols).min(t - 1)
                } else {
                    selected
                }
            }
            Key::Down => {
                let i = selected - d;
                if i / cols < (t - 1) / cols {
                    d + (i + cols).min(t - 1)
                } else {
                    selected
                }
            }
            Key::Up if selected < d => selected.checked_sub(cols).unwrap_or(selected),
            Key::Up => {
                let i = selected - d;
                if i >= cols {
                    selected - cols
                } else if d > 0 {
                    (((d - 1) / cols) * cols + i % cols).min(d - 1)
                } else {
                    selected
                }
            }
            _ => selected,
        };
        self.set_selected(to);
    }

    fn nudge(&mut self, forward: bool) -> Vec<Effect> {
        let Stage::Form { selected } = self.stage else {
            return Vec::new();
        };
        if let Some(RowView {
            row: Row::Field(k), ..
        }) = self.rows().get(selected)
            && let Some(f) = self.spec.as_ref().and_then(|s| s.get(k)).cloned()
            && f.kind == FieldKind::Choice
        {
            self.cycle_choice(&f, forward);
        }
        Vec::new()
    }

    fn cycle_choice(&mut self, f: &Field, forward: bool) {
        let cur = self.values.get(f.key).cloned().unwrap_or_default();
        let at = f.choices.iter().position(|(v, _)| *v == cur).unwrap_or(0);
        let n = f.choices.len();
        let to = if forward {
            (at + 1) % n
        } else {
            (at + n - 1) % n
        };
        self.values.insert(f.key.into(), f.choices[to].0.into());
    }

    fn back(&mut self) -> Vec<Effect> {
        match &self.stage {
            Stage::Pick { .. } | Stage::Done => {
                self.guided = false;
                self.outcome = Some(Outcome::Cancelled);
            }
            Stage::Form { .. } => {
                if self.mode == Mode::Add && self.specs.len() > 1 && self.pending.is_none() {
                    self.stage = Stage::Pick { selected: 0 };
                    self.spec = None;
                } else {
                    self.cancel_pending();
                    self.outcome = Some(Outcome::Cancelled);
                }
            }
            Stage::Keyboard { key: "address", .. } => self.back_to_pick(),
            Stage::Keyboard { .. } | Stage::Folder { .. } => self.back_to_form(),
            Stage::Working { .. } if self.spec.is_none() => {
                self.probing.clear();
                self.back_to_pick();
            }
            Stage::Working { .. } | Stage::QuickConnect { .. } => {
                self.cancel_pending();
                self.back_to_form();
            }
        }
        Vec::new()
    }

    fn take_probe(&mut self, kind: &'static str, reply: Reply) -> Vec<Effect> {
        match reply {
            Reply::Probed(Ok(sweep)) => {
                self.probe_notes.extend(sweep.rejected);
                self.take_detected(kind, sweep.found);
            }
            Reply::Probed(Err(e)) => self.probe_notes.push(e),
            _ => {}
        }
        if !self.probing.is_empty() || !matches!(self.stage, Stage::Working { .. }) {
            return Vec::new();
        }
        if self.detected.len() > self.probe_before {
            self.stage = Stage::Pick {
                selected: self.probe_before,
            };
            return Vec::new();
        }
        let mut notice = format!(
            "Nothing that this box can play answered at {}",
            self.probe_host
        );
        if let Some(first) = self.probe_notes.first() {
            notice = format!("{notice}. {first}");
        }
        self.notice = Some(notice);
        self.back_to_pick();
        Vec::new()
    }

    fn back_to_pick(&mut self) {
        let at = self
            .pick_items()
            .iter()
            .position(|i| *i == PickItem::Address)
            .unwrap_or(0);
        self.stage = Stage::Pick { selected: at };
    }

    fn back_to_form(&mut self) {
        self.guided = false;
        self.cancel_pending();
        let at = self
            .rows()
            .iter()
            .position(|r| matches!(r.row, Row::Field(_)))
            .unwrap_or(0);
        let keep = match &self.stage {
            Stage::Keyboard { key, .. } | Stage::Folder { key, .. } => self
                .rows()
                .iter()
                .position(|r| r.row == Row::Field(key))
                .unwrap_or(at),
            _ => self.form_selected_hint(),
        };
        self.stage = Stage::Form { selected: keep };
    }

    fn form_selected_hint(&self) -> usize {
        0
    }

    fn select(&mut self) -> Vec<Effect> {
        match self.stage.clone() {
            Stage::Pick { selected } => match self.pick_items().get(selected).copied() {
                Some(PickItem::Type(i)) => {
                    let kind = self.choices[i].kind;
                    self.guided = false;
                    self.choose(kind);
                    Vec::new()
                }
                Some(PickItem::Detected(i)) => {
                    let d = self.detected[i].clone();
                    self.choose(d.kind);
                    for (k, v) in &d.found.values {
                        self.values.insert(k.clone(), v.clone());
                    }
                    self.begin_guided()
                }
                Some(PickItem::Address) => {
                    self.stage = Stage::Keyboard {
                        key: "address",
                        keyboard: Box::new(
                            Keyboard::qwerty(false, "Look").with_text(&self.probe_host),
                        ),
                        notice: None,
                    };
                    Vec::new()
                }
                Some(PickItem::Skip) => {
                    self.outcome = Some(Outcome::Skipped);
                    Vec::new()
                }
                None => Vec::new(),
            },
            Stage::Form { selected } => {
                let rows = self.rows();
                let Some(row) = rows.get(selected) else {
                    return Vec::new();
                };
                self.activate(row.row.clone())
            }
            Stage::Folder {
                key,
                path,
                entries,
                selected,
                ..
            } => {
                self.folder_select(key, path, entries, selected);
                Vec::new()
            }
            Stage::QuickConnect { selected, .. } => {
                if self.has_password() && selected == 0 {
                    self.cancel_pending();
                    self.open_sign_in_user();
                } else {
                    self.back_to_form();
                }
                Vec::new()
            }
            Stage::Keyboard { .. } | Stage::Working { .. } | Stage::Done => Vec::new(),
        }
    }

    fn folder_select(&mut self, key: &'static str, path: String, entries: Vec<String>, i: usize) {
        if i == 0 {
            self.values.insert(key.into(), path);
            self.errors.retain(|(k, _)| k != key);
            self.back_to_form();
            return;
        }
        if i == 1 {
            let parent = std::path::Path::new(&path)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| "/".into());
            self.open_folder(key, parent);
            return;
        }
        if i == 2 {
            self.back_to_form();
            return;
        }
        if let Some(name) = entries.get(i - 3) {
            let next = std::path::Path::new(&path).join(name);
            self.open_folder(key, next.to_string_lossy().to_string());
        }
    }

    fn open_folder(&mut self, key: &'static str, path: String) {
        let (entries, notice) = match list_folders(&path) {
            Ok(e) => (e, None),
            Err(_) => (Vec::new(), Some("Cannot open that folder".to_string())),
        };
        self.stage = Stage::Folder {
            key,
            path,
            entries,
            selected: 0,
            notice,
        };
    }

    fn activate(&mut self, row: Row) -> Vec<Effect> {
        match row {
            Row::Field(key) => {
                self.activate_field(key);
                Vec::new()
            }
            Row::SignIn => {
                if let Err(e) = self.require_server() {
                    self.notice = Some(e);
                    return Vec::new();
                }
                self.open_sign_in_user();
                Vec::new()
            }
            Row::QuickConnect => {
                if let Err(e) = self.require_server() {
                    self.notice = Some(e);
                    return Vec::new();
                }
                self.stage = Stage::QuickConnect {
                    code: None,
                    selected: 0,
                };
                vec![self.issue(Task::QuickConnectStart)]
            }
            Row::SignOut => {
                self.signed_in = None;
                self.saved_credential = false;
                self.values.insert("credential".into(), String::new());
                self.values.insert("user".into(), String::new());
                if let Some(id) = self.edit_id.clone() {
                    let mut book = self.book.clone();
                    let _ = book.sign_out(&id);
                }
                self.notice = Some("Signed out".into());
                Vec::new()
            }
            Row::Test => {
                if let Err(e) = self.require_server() {
                    self.test = TestState::Failed(e);
                    return Vec::new();
                }
                self.test = TestState::Running;
                vec![self.issue(Task::Test)]
            }
            Row::Account => Vec::new(),
            Row::Library(i) => {
                if let Some(lib) = self.libraries.get(i).cloned() {
                    let mut hidden: Vec<String> = self
                        .values
                        .get("hidden_libraries")
                        .map(|v| {
                            v.split(',')
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(p) = hidden.iter().position(|n| *n == lib.name) {
                        hidden.remove(p);
                    } else {
                        hidden.push(lib.name);
                    }
                    self.values
                        .insert("hidden_libraries".into(), hidden.join(","));
                }
                Vec::new()
            }
            Row::Action(key) => {
                self.notice = None;
                let Some(action) = self
                    .spec
                    .as_ref()
                    .and_then(|s| s.actions.iter().find(|a| a.key == key))
                    .cloned()
                else {
                    return Vec::new();
                };
                if let Some(m) = self
                    .spec
                    .as_ref()
                    .and_then(|s| action.missing(s, &self.values))
                {
                    self.notice = Some(m);
                    return Vec::new();
                }
                if action.opens_scan {
                    self.save_then(|id| Outcome::Scan { id });
                    return Vec::new();
                }
                if key == "restart" {
                    self.restart_pending = true;
                }
                self.stage = Stage::Working {
                    what: "Working".into(),
                };
                vec![self.issue(Task::Action { key })]
            }
            Row::Reset => {
                if let Some(spec) = self.spec.clone() {
                    spec.reset(&mut self.values);
                    self.errors.clear();
                    self.notice = Some("Settings put back to their defaults".into());
                }
                Vec::new()
            }
            Row::Save => {
                self.save();
                Vec::new()
            }
            Row::Cancel => {
                self.outcome = Some(Outcome::Cancelled);
                Vec::new()
            }
        }
    }

    fn require_server(&self) -> Result<(), String> {
        let Some(spec) = &self.spec else {
            return Ok(());
        };
        let errors: Vec<_> = spec
            .validate(&self.values, &self.existing_ids, true)
            .into_iter()
            .filter(|(k, _)| k != "name")
            .collect();
        match errors.first() {
            Some((_, m)) => Err(m.clone()),
            None => Ok(()),
        }
    }

    fn open_sign_in_user(&mut self) {
        let user = self.values.get("username").cloned().unwrap_or_default();
        self.stage = Stage::Keyboard {
            key: "username",
            keyboard: Box::new(Keyboard::qwerty(false, "Next").with_text(&user)),
            notice: None,
        };
    }

    fn activate_field(&mut self, key: &'static str) {
        let Some(f) = self.spec.as_ref().and_then(|s| s.get(key)).cloned() else {
            return;
        };
        match f.kind {
            FieldKind::Toggle => {
                let on = self.values.get(key).map(String::as_str) == Some("true");
                self.values
                    .insert(key.into(), if on { "false" } else { "true" }.into());
            }
            FieldKind::Choice => self.cycle_choice(&f, true),
            FieldKind::Folder => {
                let start = self
                    .values
                    .get(key)
                    .filter(|v| std::path::Path::new(v.as_str()).is_dir())
                    .cloned()
                    .unwrap_or_else(|| "/".into());
                self.open_folder(key, start);
            }
            _ => {
                let text = if f.is_secret() {
                    String::new()
                } else {
                    self.values.get(key).cloned().unwrap_or_default()
                };
                self.stage = Stage::Keyboard {
                    key: f.key,
                    keyboard: Box::new(Keyboard::qwerty(f.is_secret(), "Done").with_text(&text)),
                    notice: None,
                };
            }
        }
    }

    fn keyboard_done(&mut self) -> Vec<Effect> {
        let Stage::Keyboard { key, keyboard, .. } = self.stage.clone() else {
            return Vec::new();
        };
        let text = keyboard.text().to_string();
        if key == "address" {
            let host = text.trim().to_string();
            if host.is_empty() {
                if let Stage::Keyboard { notice, .. } = &mut self.stage {
                    *notice = Some("Enter the address of the server".into());
                }
                return Vec::new();
            }
            self.guided = false;
            self.probe_host = host.clone();
            self.probe_before = self.detected.len();
            self.probe_notes.clear();
            self.notice = None;
            self.stage = Stage::Working {
                what: format!("Trying the usual ports on {host}"),
            };
            let mut out = Vec::new();
            for kind in self.probe_kinds() {
                let id = self.next_id;
                self.next_id += 1;
                self.probing.push((id, kind));
                out.push(Effect {
                    id,
                    kind,
                    values: Values::new(),
                    credential: None,
                    task: Task::Probe { host: host.clone() },
                });
            }
            return out;
        }
        if key == "username" {
            self.values.insert("username".into(), text);
            self.stage = Stage::Keyboard {
                key: "password",
                keyboard: Box::new(Keyboard::qwerty(true, "Sign in")),
                notice: None,
            };
            return Vec::new();
        }
        if key == "password" {
            self.stage = Stage::Working {
                what: "Signing in".into(),
            };
            let user = self.values.get("username").cloned().unwrap_or_default();
            return vec![self.issue(Task::SignIn {
                user,
                password: text,
            })];
        }
        let Some(f) = self.spec.as_ref().and_then(|s| s.get(key)).cloned() else {
            return Vec::new();
        };
        if f.is_secret() {
            self.values.insert(key.into(), text);
            self.back_to_form();
            return Vec::new();
        }
        match f.normalise(&text) {
            Ok(v) => {
                self.values.insert(key.into(), v);
                self.errors.retain(|(k, _)| k != key);
                self.back_to_form();
            }
            Err(m) => {
                if let Stage::Keyboard { notice, .. } = &mut self.stage {
                    *notice = Some(m);
                }
            }
        }
        Vec::new()
    }

    fn tick(&mut self, dt: f32) -> Vec<Effect> {
        let Stage::QuickConnect { code: Some(_), .. } = &self.stage else {
            return Vec::new();
        };
        if self.pending.is_some() {
            return Vec::new();
        }
        let Some(secret) = self.secret.clone() else {
            return Vec::new();
        };
        self.poll_clock += dt;
        if self.poll_clock < POLL_SECS {
            return Vec::new();
        }
        self.poll_clock = 0.0;
        vec![self.issue(Task::QuickConnectPoll { secret })]
    }

    fn signed(&mut self, account: Account) {
        self.values.insert("credential".into(), account.credential);
        self.values.insert("user".into(), account.user_name.clone());
        self.signed_in = Some(account.user_name);
        self.notice = None;
        self.test = TestState::Idle;
    }

    fn fail_to_form(&mut self, message: String) {
        self.cancel_pending();
        self.notice = Some(message);
        self.back_to_form();
    }

    fn reply(&mut self, reply: Reply) -> Vec<Effect> {
        match reply {
            Reply::Tested(r) => {
                if std::mem::take(&mut self.guided)
                    && let Ok(report) = &r
                {
                    if let Some(u) = &report.user {
                        self.values.insert("user".into(), u.clone());
                    }
                    self.save();
                    if self.outcome.is_some() {
                        return Vec::new();
                    }
                }
                self.test = match r {
                    Ok(report) => {
                        if let Some(u) = &report.user {
                            self.signed_in = Some(u.clone());
                            self.values.insert("user".into(), u.clone());
                        }
                        TestState::Passed(report)
                    }
                    Err(e) => TestState::Failed(e),
                };
                if matches!(self.test, TestState::Passed(_))
                    && self.spec.as_ref().is_some_and(|s| s.libraries)
                {
                    return vec![self.issue(Task::Libraries)];
                }
            }
            Reply::Libraries(r) => {
                if let Ok(l) = r {
                    self.libraries = l;
                }
            }
            Reply::Detected(_) | Reply::Swept(_) | Reply::Probed(_) => {}
            Reply::SignedIn(r) => match r {
                Ok(account) => {
                    self.signed(account);
                    if self.guided {
                        return self.finish_guided();
                    }
                    self.back_to_form();
                    self.notice = self.signed_in.as_ref().map(|u| format!("Signed in as {u}"));
                    return self.start_libraries();
                }
                Err(e) => self.fail_to_form(e.message().to_string()),
            },
            Reply::QuickConnectStarted(r) => match r {
                Ok(t) => {
                    self.secret = Some(t.secret);
                    self.poll_clock = 0.0;
                    self.stage = Stage::QuickConnect {
                        code: Some(t.code),
                        selected: 0,
                    };
                }
                Err(e)
                    if self.guided
                        && self
                            .spec
                            .as_ref()
                            .is_some_and(|s| s.has_style(SignIn::UserPassword)) =>
                {
                    self.cancel_pending();
                    self.open_sign_in_user();
                    if let Stage::Keyboard { notice, .. } = &mut self.stage {
                        *notice = Some(e.message().to_string());
                    }
                }
                Err(e) => self.fail_to_form(e.message().to_string()),
            },
            Reply::QuickConnectPolled(r) => match r {
                Ok(QuickConnectState::Authorized) => {
                    let secret = self.secret.clone().unwrap_or_default();
                    self.stage = Stage::Working {
                        what: "Signing in".into(),
                    };
                    return vec![self.issue(Task::QuickConnectFinish { secret })];
                }
                Ok(QuickConnectState::Pending) => self.poll_failures = 0,
                Ok(QuickConnectState::Expired) => {
                    self.fail_to_form("The code expired, try again".into())
                }
                Err(e) => {
                    self.poll_failures += 1;
                    if self.poll_failures >= POLL_FAILURES_ALLOWED {
                        self.fail_to_form(e.message().to_string());
                    }
                }
            },
            Reply::Acted(r) => {
                if self.restart_pending {
                    self.restart_pending = false;
                    self.reload = true;
                }
                if r.is_ok() {
                    for k in ["station_name", "station_url"] {
                        if self.values.contains_key(k) {
                            self.values.insert(k.into(), String::new());
                        }
                    }
                }
                self.notice = Some(match r {
                    Ok(m) | Err(m) => m,
                });
                self.back_to_form();
            }
        }
        if matches!(self.stage, Stage::Working { .. }) {
            self.back_to_form();
        }
        Vec::new()
    }

    fn save(&mut self) {
        self.save_then(|id| Outcome::Saved { id });
    }

    fn save_then(&mut self, then: impl FnOnce(String) -> Outcome) {
        let Some(spec) = self.spec.clone() else {
            return;
        };
        let mut book = self.book.clone();
        let result = match (self.mode, self.edit_id.clone()) {
            (Mode::Edit, Some(id)) => book.edit(&spec, &id, &self.values).map(|_| id),
            _ => book.add(&spec, &self.values).map(|(_, id)| id),
        };
        match result {
            Ok(id) => {
                self.stage = Stage::Done;
                self.outcome = Some(then(id));
            }
            Err(e) => {
                self.errors =
                    spec.validate(&self.values, &self.existing_ids, self.mode == Mode::Edit);
                self.notice = Some(e);
            }
        }
    }

    pub fn start_libraries(&mut self) -> Vec<Effect> {
        let wanted = self.spec.as_ref().is_some_and(|s| s.libraries);
        if wanted && self.credential_now().is_some() && self.pending.is_none() {
            return vec![self.issue(Task::Libraries)];
        }
        Vec::new()
    }

    pub fn start_test(&mut self) -> Vec<Effect> {
        let at = self.rows().iter().position(|r| r.row == Row::Test);
        match at {
            Some(i) => {
                self.set_selected(i);
                self.activate(Row::Test)
            }
            None => Vec::new(),
        }
    }

    pub fn connector_of(&self, kind: &str) -> Option<Arc<dyn Connector>> {
        self.connectors
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, c)| c.clone())
    }

    pub fn connectors(&self) -> Vec<(&'static str, Arc<dyn Connector>)> {
        self.connectors.clone()
    }

    pub fn connector(&self) -> Option<Arc<dyn Connector>> {
        let kind = self.spec.as_ref()?.kind;
        self.connectors
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, c)| c.clone())
    }

    pub fn suggested_id(&self) -> String {
        let name = self.values.get("name").cloned().unwrap_or_default();
        let kind = self.spec.as_ref().map(|s| s.kind).unwrap_or("source");
        auto_id(&name, kind, &self.existing_ids)
    }
}

pub fn run_effect(connectors: &[(&'static str, Arc<dyn Connector>)], effect: &Effect) -> Reply {
    match connectors.iter().find(|(k, _)| *k == effect.kind) {
        Some((_, c)) => run_task(&**c, effect),
        None => {
            let no = "This kind of source has nothing to run here".to_string();
            match effect.task {
                Task::Test => Reply::Tested(Err(no)),
                Task::Detect => Reply::Swept(Err(no)),
                Task::Probe { .. } => Reply::Probed(Err(no)),
                Task::SignIn { .. } | Task::QuickConnectFinish { .. } => {
                    Reply::SignedIn(Err(ApiError::Rejected(no)))
                }
                Task::QuickConnectStart => Reply::QuickConnectStarted(Err(ApiError::Rejected(no))),
                Task::QuickConnectPoll { .. } => {
                    Reply::QuickConnectPolled(Err(ApiError::Rejected(no)))
                }
                Task::Libraries => Reply::Libraries(Ok(Vec::new())),
                Task::Action { .. } => Reply::Acted(Err(no)),
            }
        }
    }
}

pub fn run_task(connector: &dyn Connector, effect: &Effect) -> Reply {
    let cred = effect.credential.as_deref();
    match &effect.task {
        Task::Detect => Reply::Swept(connector.sweep()),
        Task::Probe { host } => Reply::Probed(connector.probe(host)),
        Task::Test => Reply::Tested(connector.test(&effect.values, cred)),
        Task::SignIn { user, password } => {
            Reply::SignedIn(connector.sign_in(&effect.values, user, password))
        }
        Task::QuickConnectStart => {
            Reply::QuickConnectStarted(connector.quick_connect_start(&effect.values))
        }
        Task::QuickConnectPoll { secret } => {
            Reply::QuickConnectPolled(connector.quick_connect_poll(&effect.values, secret))
        }
        Task::QuickConnectFinish { secret } => {
            Reply::SignedIn(connector.quick_connect_finish(&effect.values, secret))
        }
        Task::Libraries => Reply::Libraries(connector.libraries(&effect.values, cred)),
        Task::Action { key } => {
            Reply::Acted(connector.action(key, &effect.values, cred, &Values::new()))
        }
    }
}
