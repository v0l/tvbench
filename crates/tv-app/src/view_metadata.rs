use glass_bench_render::Painter;
use tv_core::focus::{Focus, Key, Nav};
use tv_core::geom::Color;
use tv_core::metadata::enricher::{self, Enricher};
use tv_core::metadata::{
    Mode, TMDB, TMDB_NOTICE, TVDB, TVDB_NOTICE, secret_ref, service_name,
};
use tv_core::setup::Keyboard;
use tv_core::setup::keyboard::Outcome as KeyOutcome;
use tv_core::text_field::Edit;

use crate::app::Env;
use crate::jobs::Job;
use crate::osk;
use crate::panel::{ListLook, Panel, PanelOutcome, PanelRow, paint_backdrop, paint_list};
use crate::pointer::Hits;
use crate::stage::Stage;
use crate::ui::{self, txt};

const THRESHOLDS: [u8; 5] = [70, 80, 85, 90, 95];

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Source(String),
    Key(&'static str),
    Pin,
    Test(&'static str),
    Threshold,
    ClearCache,
    Pause,
    RetryFailed,
    WhilePlaying,
    Budget(&'static str),
}

struct Row {
    row: PanelRow,
    act: Option<Act>,
}

struct Entry {
    service: &'static str,
    pin: bool,
    kb: Keyboard,
}

pub struct MetadataView {
    enricher: Option<Enricher>,
    sources: Vec<(String, String)>,
    sel: usize,
    entry: Option<Entry>,
    testing: Option<(&'static str, Job<Result<String, String>>)>,
    results: Vec<(&'static str, Result<String, String>)>,
    message: Option<String>,
    keys: ui::FocusAnim,
    last_key_focus: Option<(usize, usize)>,
    gate: Option<tv_core::metadata::worker::Gate>,
    current: Option<String>,
    t: f32,
    hits: Hits,
}

fn mask(key: &str) -> String {
    let n = key.chars().count();
    if n <= 4 {
        "Saved".to_string()
    } else {
        format!("Saved, ends {}", key.chars().skip(n - 4).collect::<String>())
    }
}

fn size_label(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / 1048576.0)
    }
}

impl MetadataView {
    pub fn new(env: &Env) -> MetadataView {
        let sources = env
            .data
            .registry
            .entries()
            .iter()
            .map(|e| (e.id.clone(), env.data.registry.badge(&e.id)))
            .collect();
        MetadataView {
            enricher: crate::data::metadata_enricher(&crate::config::config_dir()),
            sources,
            sel: 0,
            entry: None,
            testing: None,
            results: Vec::new(),
            message: None,
            keys: ui::FocusAnim::new(),
            last_key_focus: None,
            gate: None,
            current: None,
            t: 0.0,
            hits: Hits::default(),
        }
    }

    pub fn with_enricher(env: &Env, enricher: Enricher) -> MetadataView {
        let mut v = MetadataView::new(env);
        v.enricher = Some(enricher);
        v
    }

    pub fn in_text_entry(&self) -> bool {
        self.entry.is_some()
    }

    pub fn labels(&self) -> Vec<String> {
        self.rows().into_iter().map(|r| r.row.title).collect()
    }

    pub fn values(&self) -> Vec<(String, String)> {
        self.rows()
            .into_iter()
            .map(|r| (r.row.title, r.row.value))
            .collect()
    }

    pub fn select_row(&mut self, title: &str) -> bool {
        match self.rows().iter().position(|r| r.row.title == title) {
            Some(i) => {
                self.sel = i;
                true
            }
            None => false,
        }
    }

    pub fn testing(&self) -> bool {
        self.testing.is_some()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    fn secret(&self, service: &str) -> Option<String> {
        self.enricher
            .as_ref()?
            .config()
            .secret(&secret_ref(service))
            .filter(|s| !s.trim().is_empty())
    }

    fn rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        let Some(e) = &self.enricher else {
            out.push(Row {
                row: PanelRow {
                    title: "Metadata is not available".into(),
                    detail: "The settings database could not be opened".into(),
                    bad: true,
                    ..PanelRow::default()
                },
                act: None,
            });
            return out;
        };
        for (id, name) in &self.sources {
            let mode = e.mode(id);
            out.push(Row {
                row: PanelRow {
                    title: name.clone(),
                    detail: if mode == Mode::Off {
                        "Uses only what the source provides. Nothing is sent".into()
                    } else {
                        "Fills in missing details from the service".into()
                    },
                    value: mode.label().into(),
                    ..PanelRow::default()
                },
                act: Some(Act::Source(id.clone())),
            });
        }
        for (svc, label, hint, notice) in [
            (
                TMDB,
                "TMDB read access token",
                "Recommended. The v4 token is sent in a header. A v3 key also works but goes in the web address",
                TMDB_NOTICE,
            ),
            (
                TVDB,
                "TheTVDB project key",
                "Your own key. It stays on this box and is never exported",
                TVDB_NOTICE,
            ),
        ] {
            let key = self.secret(svc);
            out.push(Row {
                row: PanelRow {
                    title: label.into(),
                    detail: hint.into(),
                    value: key.as_deref().map(mask).unwrap_or_else(|| "Not set".into()),
                    ..PanelRow::default()
                },
                act: Some(Act::Key(svc)),
            });
            out.push(Row {
                row: PanelRow {
                    title: service_name(svc).into(),
                    detail: notice.into(),
                    dim: true,
                    ..PanelRow::default()
                },
                act: None,
            });
        }
        out.push(Row {
            row: PanelRow {
                title: "TheTVDB subscriber PIN".into(),
                detail: "Only needed for a user supported key".into(),
                value: if e
                    .config()
                    .secret(&tv_core::metadata::pin_ref(TVDB))
                    .is_some_and(|p| !p.is_empty())
                {
                    "Saved".into()
                } else {
                    "Not set".into()
                },
                ..PanelRow::default()
            },
            act: Some(Act::Pin),
        });
        for (svc, label) in [(TMDB, "Test TMDB"), (TVDB, "Test TheTVDB")] {
            let (value, detail, bad) = match &self.testing {
                Some((s, _)) if *s == svc => ("Testing".to_string(), String::new(), false),
                _ => match self.results.iter().rev().find(|(s, _)| *s == svc) {
                    Some((_, Ok(t))) => ("OK".to_string(), t.clone(), false),
                    Some((_, Err(t))) => ("Failed".to_string(), t.clone(), true),
                    None => (
                        String::new(),
                        "Asks the service about one well known title".into(),
                        false,
                    ),
                },
            };
            out.push(Row {
                row: PanelRow {
                    title: label.into(),
                    detail,
                    value,
                    bad,
                    ..PanelRow::default()
                },
                act: Some(Act::Test(svc)),
            });
        }
        out.push(Row {
            row: PanelRow {
                title: "Match confidence needed".into(),
                detail: "Lower fills in more titles and risks wrong ones. Below it you pick with Fix match".into(),
                value: format!("{} percent", e.threshold()),
                ..PanelRow::default()
            },
            act: Some(Act::Threshold),
        });
        out.push(Row {
            row: PanelRow {
                title: "Background worker".into(),
                detail: self.worker_detail(e),
                value: self
                    .gate
                    .map(|g| g.label().to_string())
                    .unwrap_or_else(|| "Idle".into()),
                ..PanelRow::default()
            },
            act: None,
        });
        let paused = e.config().setting(&tv_store::settings::METADATA_PAUSED);
        out.push(Row {
            row: PanelRow {
                title: if paused { "Resume" } else { "Pause" }.into(),
                detail: "Stops or continues filling in details in the background".into(),
                ..PanelRow::default()
            },
            act: Some(Act::Pause),
        });
        out.push(Row {
            row: PanelRow {
                title: "Retry failed".into(),
                detail: "Puts every failed item back in the queue".into(),
                value: e.library().work_counts().failed.to_string(),
                ..PanelRow::default()
            },
            act: Some(Act::RetryFailed),
        });
        out.push(Row {
            row: PanelRow {
                title: "Fetch while playing".into(),
                detail: "Off keeps the box free for video".into(),
                value: if e.config().setting(&tv_store::settings::METADATA_WHILE_PLAYING) {
                    "On"
                } else {
                    "Off"
                }
                .into(),
                ..PanelRow::default()
            },
            act: Some(Act::WhilePlaying),
        });
        for svc in [TMDB, TVDB] {
            let day = (e.clock())() / tv_core::metadata::worker::DAY_SECS;
            out.push(Row {
                row: PanelRow {
                    title: format!("{} requests per day", service_name(svc)),
                    detail: format!(
                        "Used today: {}. The default is the most the service's published limits allow a small app",
                        e.library().budget_used(svc, day)
                    ),
                    value: tv_core::metadata::worker::budget_of(e.config(), svc).to_string(),
                    ..PanelRow::default()
                },
                act: Some(Act::Budget(svc)),
            });
        }
        out.push(Row {
            row: PanelRow {
                title: "Clear metadata cache".into(),
                detail: "Saved answers are used when the box is offline".into(),
                value: size_label(e.cache_bytes()),
                ..PanelRow::default()
            },
            act: Some(Act::ClearCache),
        });
        out
    }

    fn worker_detail(&self, e: &Enricher) -> String {
        let c = e.library().work_counts();
        let mut s = format!(
            "{} waiting, {} done, {} failed, {} skipped",
            c.open(),
            c.done,
            c.failed,
            c.skipped
        );
        if let Some(cur) = &self.current {
            s.push_str(&format!(". Now: {cur}"));
        }
        s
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

    fn open_entry(&mut self, service: &'static str, pin: bool) {
        let label: &'static str = "Save";
        self.entry = Some(Entry {
            service,
            pin,
            kb: Keyboard::new(true, label),
        });
    }

    fn save_entry(&mut self) {
        let Some(e) = self.entry.take() else { return };
        let Some(en) = &self.enricher else { return };
        let text = e.kb.text().trim().to_string();
        let reference = if e.pin {
            tv_core::metadata::pin_ref(e.service)
        } else {
            secret_ref(e.service)
        };
        let result = if text.is_empty() {
            en.config().remove_secret(&reference)
        } else {
            en.config().set_secret(&reference, &text)
        };
        self.message = Some(match result {
            Ok(()) if text.is_empty() => "Removed".into(),
            Ok(()) => "Saved on this box".into(),
            Err(e) => format!("Could not save: {e}"),
        });
    }

    fn start_test(&mut self, svc: &'static str) {
        if self.testing.is_some() {
            return;
        }
        let Some(en) = &self.enricher else { return };
        if self.secret(svc).is_none() {
            self.results
                .push((svc, Err(format!("Add a {} key first", service_name(svc)))));
            return;
        }
        let services = tv_providers::metadata_glue::services(
            en.config().clone(),
            crate::data::locale_tag(),
        );
        self.testing = Some((
            svc,
            Job::spawn(std::time::Duration::from_secs(25), move |_| {
                match services(svc) {
                    Some(s) => s.test().map_err(|e| e.to_string()),
                    None => Err("No key".into()),
                }
            }),
        ));
    }

    fn act(&mut self) -> PanelOutcome {
        let rows = self.rows();
        let Some(act) = rows.get(self.sel).and_then(|r| r.act.clone()) else {
            return PanelOutcome::None;
        };
        self.message = None;
        match act {
            Act::Source(id) => {
                if let Some(e) = &self.enricher {
                    let next = e.mode(&id).next();
                    if let Err(err) = enricher::set_mode(e.config(), &id, next) {
                        self.message = Some(err);
                    }
                }
            }
            Act::Key(s) => self.open_entry(s, false),
            Act::Pin => self.open_entry(TVDB, true),
            Act::Test(s) => self.start_test(s),
            Act::Threshold => {
                if let Some(e) = &self.enricher {
                    let cur = e.threshold();
                    let i = THRESHOLDS.iter().position(|t| *t == cur).unwrap_or(2);
                    let next = THRESHOLDS[(i + 1) % THRESHOLDS.len()];
                    let _ = e
                        .config()
                        .set_setting(&tv_store::settings::METADATA_THRESHOLD, &next);
                }
            }
            Act::Pause => {
                if let Some(e) = &self.enricher {
                    let now = e.config().setting(&tv_store::settings::METADATA_PAUSED);
                    let _ = e
                        .config()
                        .set_setting(&tv_store::settings::METADATA_PAUSED, &!now);
                }
            }
            Act::RetryFailed => {
                if let Some(e) = &self.enricher {
                    let n = e.library().work_retry_failed((e.clock())()).unwrap_or(0);
                    self.message = Some(format!("{n} items queued again"));
                }
            }
            Act::WhilePlaying => {
                if let Some(e) = &self.enricher {
                    let now = e
                        .config()
                        .setting(&tv_store::settings::METADATA_WHILE_PLAYING);
                    let _ = e
                        .config()
                        .set_setting(&tv_store::settings::METADATA_WHILE_PLAYING, &!now);
                }
            }
            Act::Budget(svc) => {
                if let Some(e) = &self.enricher {
                    let cur = tv_core::metadata::worker::budget_of(e.config(), svc);
                    let base = tv_core::metadata::worker::default_budget(svc);
                    let steps = [base / 4, base / 2, base, base * 2];
                    let i = steps.iter().position(|s| *s == cur).unwrap_or(2);
                    let mut map = e.config().setting(&tv_store::settings::METADATA_BUDGET);
                    map.insert(svc.to_string(), steps[(i + 1) % steps.len()]);
                    let _ = e.config().set_setting(&tv_store::settings::METADATA_BUDGET, &map);
                }
            }
            Act::ClearCache => {
                if let Some(e) = &self.enricher {
                    self.message = Some(match e.clear_cache() {
                        Ok(()) => "Metadata cache cleared".into(),
                        Err(err) => format!("Could not clear: {err}"),
                    });
                }
            }
        }
        PanelOutcome::None
    }
}

impl Panel for MetadataView {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        if let Some(e) = &mut self.entry {
            match e.kb.press(key) {
                KeyOutcome::Done => self.save_entry(),
                KeyOutcome::Back => self.entry = None,
                KeyOutcome::None => {}
            }
            return PanelOutcome::None;
        }
        match key {
            Key::Up => self.move_sel(false),
            Key::Down => self.move_sel(true),
            Key::Back => return PanelOutcome::Close,
            Key::Select => return self.act(),
            _ => {}
        }
        PanelOutcome::None
    }

    fn step(&mut self, dt: f32, env: &Env) {
        self.t += dt;
        self.gate = env.metadata_view.gate;
        self.current = env.metadata_view.status.as_ref().and_then(|s| s.current.clone());
        if let Some((svc, job)) = &mut self.testing
            && let Some(r) = job.poll()
        {
            let svc = *svc;
            self.results.retain(|(s, _)| *s != svc);
            self.results.push((svc, r));
            self.testing = None;
        }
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

    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        paint_backdrop(p, env);
        if let Some(e) = &self.entry {
            self.hits.begin();
            let title = if e.pin {
                "TheTVDB subscriber PIN".to_string()
            } else {
                format!("{} key", service_name(e.service))
            };
            osk::paint_entry(
                st,
                p,
                &mut self.hits,
                &env.layout,
                &osk::EntryPaint {
                    kb: &e.kb,
                    keys: &self.keys,
                    time: self.t,
                    reduced: env.settings.reduced,
                    title: &title,
                    line: "Use Show to check what you typed",
                    line_color: txt(0.7),
                },
            );
            return;
        }
        let rows: Vec<PanelRow> = self.rows().into_iter().map(|r| r.row).collect();
        let sub = match (&self.message, &self.testing) {
            (_, Some(_)) => "Asking the service".to_string(),
            (Some(m), _) => m.clone(),
            _ => "Off by default. Only a title and year are sent, never paths or server names".to_string(),
        };
        let _ = Color::WHITE;
        paint_list(
            p,
            &mut self.hits,
            env,
            &ListLook {
                title: "Metadata",
                sub: &sub,
                header_meter: None,
                rows: &rows,
                selected: self.sel,
            },
        );
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        if self.rows().get(row).is_some_and(|r| r.act.is_some()) {
            self.sel = row;
        }
    }

    fn focus_cell(&mut self, row: usize, col: usize) {
        if let Some(e) = &mut self.entry {
            e.kb.focus_cell(row, col);
        } else {
            self.focus_at(row);
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        MetadataView::rows(self).into_iter().map(|r| r.row).collect()
    }

    fn selected(&self) -> usize {
        self.sel
    }

    fn keyboard(&self) -> Option<&Keyboard> {
        self.entry.as_ref().map(|e| &e.kb)
    }

    fn type_char(&mut self, c: char) {
        if let Some(e) = &mut self.entry {
            e.kb.type_char(c);
        }
    }

    fn backspace(&mut self) {
        if let Some(e) = &mut self.entry {
            e.kb.backspace();
        }
    }

    fn edit(&mut self, ed: Edit) {
        if let Some(e) = &mut self.entry {
            e.kb.edit(ed);
        }
    }

    fn submit(&mut self) -> crate::panel::PanelOutcome {
        if self.entry.is_some() {
            self.save_entry();
        }
        crate::panel::PanelOutcome::None
    }

    fn nav(&mut self, n: Nav) {
        if let Some(e) = &mut self.entry {
            e.kb.navigate(n);
        }
    }

    fn busy(&self) -> bool {
        self.testing.is_some()
    }
}
