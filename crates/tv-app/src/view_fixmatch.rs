use glass_bench_core::focus::{Focus, Key, Nav};
use glass_bench_core::keyboard::Keyboard;
use glass_bench_core::keyboard::Outcome as KeyOutcome;
use glass_bench_core::text_field::Edit;
use glass_bench_render::Painter;
use tv_core::media::{MediaItem, MediaKind};
use tv_core::metadata::enricher::{Choice, Enricher};
use tv_core::metadata::{Candidate, SearchKind, TMDB, TVDB, service_name};

use crate::app::Env;
use crate::jobs::Job;
use crate::osk;
use crate::panel::{Panel, PanelOutcome, PanelRow, show_backdrop};
use crate::stage::Stage;
use crate::ui::{self, txt};
use glass_bench_core::router::Hits;

type Found = Result<Vec<(Candidate, u8)>, String>;

enum Act {
    Pick(usize),
    EnterId(&'static str),
    NoMatch,
    Reset,
}

pub struct FixMatchView {
    enricher: Option<Enricher>,
    source: String,
    key: String,
    kind: SearchKind,
    title: String,
    job: Option<Job<Found>>,
    found: Vec<(Candidate, u8)>,
    error: Option<String>,
    sel: usize,
    entry: Option<(&'static str, Keyboard)>,
    keys: ui::FocusAnim,
    last_key_focus: Option<(usize, usize)>,
    t: f32,
    hits: Hits,
    list: crate::panel_list::PanelList,
}

pub fn offered(item: &MediaItem) -> bool {
    matches!(
        item.kind,
        MediaKind::Movie | MediaKind::Show | MediaKind::Anime
    )
}

impl FixMatchView {
    pub fn new(item: &MediaItem) -> FixMatchView {
        let enricher = crate::data::metadata_enricher(&crate::config::config_dir());
        FixMatchView::with_enricher(item, enricher)
    }

    pub fn with_enricher(item: &MediaItem, enricher: Option<Enricher>) -> FixMatchView {
        let kind = if item.kind == MediaKind::Movie {
            SearchKind::Movie
        } else {
            SearchKind::Tv
        };
        let source = item.id.provider.clone();
        let job = enricher.clone().map(|e| {
            let it = item.clone();
            let src = source.clone();
            Job::spawn(std::time::Duration::from_secs(25), move |_| {
                e.candidates(&src, &it, None).map_err(|err| err.to_string())
            })
        });
        FixMatchView {
            enricher,
            source,
            key: item.id.to_string(),
            kind,
            title: item.title.clone(),
            job,
            found: Vec::new(),
            error: None,
            sel: 0,
            entry: None,
            keys: ui::FocusAnim::new(),
            last_key_focus: None,
            t: 0.0,
            hits: crate::ui::hits(),
            list: crate::panel_list::PanelList::new(),
        }
    }

    pub fn loading(&self) -> bool {
        self.job.is_some()
    }

    pub fn labels(&self) -> Vec<String> {
        self.build().into_iter().map(|(r, _)| r.title).collect()
    }

    pub fn select_row(&mut self, title: &str) -> bool {
        match self.build().iter().position(|(r, _)| r.title == title) {
            Some(i) => {
                self.sel = i;
                true
            }
            None => false,
        }
    }

    fn build(&self) -> Vec<(PanelRow, Act)> {
        let mut out = Vec::new();
        for (i, (c, score)) in self.found.iter().enumerate() {
            let year = c.year.map(|y| format!(" ({y})")).unwrap_or_default();
            out.push((
                PanelRow {
                    title: format!("{}{}", c.title, year),
                    detail: c
                        .overview
                        .clone()
                        .unwrap_or_else(|| format!("{} id {}", service_name(&c.service), c.id)),
                    value: format!("{} {}", service_name(&c.service), score),
                    ..PanelRow::default()
                },
                Act::Pick(i),
            ));
        }
        let mode = self
            .enricher
            .as_ref()
            .map(|e| e.mode(&self.source))
            .unwrap_or_default();
        for svc in mode.services() {
            let svc: &'static str = if *svc == TMDB { TMDB } else { TVDB };
            out.push((
                PanelRow {
                    title: format!("Enter a {} id", service_name(svc)),
                    detail: "Paste the number from the service website".into(),
                    ..PanelRow::default()
                },
                Act::EnterId(svc),
            ));
        }
        out.push((
            PanelRow {
                title: "None of these".into(),
                detail: "Keep what the source gives and stop asking".into(),
                ..PanelRow::default()
            },
            Act::NoMatch,
        ));
        out.push((
            PanelRow {
                title: "Reset to automatic".into(),
                detail: "Forget a choice made before".into(),
                ..PanelRow::default()
            },
            Act::Reset,
        ));
        out
    }

    fn act(&mut self) -> PanelOutcome {
        let rows = self.build();
        let Some((_, act)) = rows.into_iter().nth(self.sel) else {
            return PanelOutcome::None;
        };
        let Some(e) = self.enricher.clone() else {
            return PanelOutcome::Close;
        };
        match act {
            Act::Pick(i) => {
                if let Some((c, _)) = self.found.get(i) {
                    let _ = e.choose(
                        &self.key,
                        &Choice {
                            service: c.service.clone(),
                            kind: self.kind,
                            id: c.id.clone(),
                        },
                    );
                    return PanelOutcome::Reload;
                }
            }
            Act::EnterId(svc) => self.entry = Some((svc, Keyboard::qwerty(false, "Use"))),
            Act::NoMatch => {
                let _ = e.choose_none(&self.key);
                return PanelOutcome::Reload;
            }
            Act::Reset => {
                let _ = e.forget_choice(&self.key);
                return PanelOutcome::Reload;
            }
        }
        PanelOutcome::None
    }

    fn use_typed_id(&mut self) -> PanelOutcome {
        let Some((svc, kb)) = self.entry.take() else {
            return PanelOutcome::None;
        };
        let id: String = kb.text().trim().to_string();
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            self.error = Some("An id is only digits".into());
            return PanelOutcome::None;
        }
        if let Some(e) = &self.enricher {
            let _ = e.choose(
                &self.key,
                &Choice {
                    service: svc.to_string(),
                    kind: self.kind,
                    id,
                },
            );
            return PanelOutcome::Reload;
        }
        PanelOutcome::None
    }

    pub fn changed(&self) -> bool {
        false
    }
}

impl Panel for FixMatchView {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        if let Some((_, kb)) = &mut self.entry {
            match kb.press(key) {
                KeyOutcome::Done => return self.use_typed_id(),
                KeyOutcome::None | KeyOutcome::Back => {}
            }
            return PanelOutcome::None;
        }
        let n = self.build().len();
        match key {
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Down => {
                if self.sel + 1 < n {
                    self.sel += 1;
                }
            }
            Key::Select => return self.act(),
            _ => {}
        }
        PanelOutcome::None
    }

    fn step(&mut self, dt: f32, env: &Env) {
        self.t += dt;
        self.list.step(&self.hits, dt);
        if let Some(job) = &mut self.job
            && let Some(r) = job.poll()
        {
            self.job = None;
            match r {
                Ok(list) => self.found = list,
                Err(e) => self.error = Some(e),
            }
        }
        if let Some((_, kb)) = &self.entry {
            let f = kb.focus();
            if self.last_key_focus != Some(f) {
                self.keys.moved_to(Focus { row: f.0, col: f.1 });
                self.keys.sync(kb.grid(), self.last_key_focus.is_none());
                self.last_key_focus = Some(f);
            }
        } else {
            self.last_key_focus = None;
        }
        self.keys.step(dt, env.settings.reduced);
    }

    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        show_backdrop(p, env);
        if let Some((svc, kb)) = &self.entry {
            self.hits.begin();
            osk::show_entry(
                st,
                p,
                &mut self.hits,
                &env.layout,
                &osk::EntryPaint {
                    kb,
                    keys: &self.keys,
                    time: self.t,
                    reduced: env.settings.reduced,
                    title: &format!("{} id for {}", service_name(svc), self.title),
                    line: "Digits only",
                    line_color: txt(0.7),
                },
            );
            return;
        }
        let rows: Vec<PanelRow> = self.build().into_iter().map(|(r, _)| r).collect();
        let sub = if self.job.is_some() {
            "Asking the service".to_string()
        } else if let Some(e) = &self.error {
            e.clone()
        } else {
            format!("Pick the right match for {}", self.title)
        };
        self.list.paint(
            p,
            &mut self.hits,
            env,
            &crate::panel_list::ListLook::of("Fix match", &sub, &rows, self.sel),
        );
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        self.sel = row;
    }

    fn focus_cell(&mut self, row: usize, col: usize) {
        if let Some((_, kb)) = &mut self.entry {
            kb.focus_cell(row, col);
        } else {
            self.focus_at(row);
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        self.build().into_iter().map(|(r, _)| r).collect()
    }

    fn selected(&self) -> usize {
        self.sel
    }

    fn close_keyboard(&mut self) -> bool {
        self.entry.take().is_some()
    }

    fn keyboard(&self) -> Option<&Keyboard> {
        self.entry.as_ref().map(|(_, k)| k)
    }

    fn edit(&mut self, ed: Edit) {
        if let Some((_, kb)) = &mut self.entry {
            kb.edit(ed);
        }
    }

    fn submit(&mut self) -> PanelOutcome {
        if self.entry.is_some() {
            return self.use_typed_id();
        }
        PanelOutcome::None
    }

    fn nav(&mut self, n: Nav) {
        if let Some((_, kb)) = &mut self.entry {
            kb.navigate(n);
        }
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }
}
