use glass_bench_render::Painter;
use tv_core::focus::Key;
use tv_core::media::MediaId;

use crate::app::Env;
use crate::data::LiveEntry;
use crate::jobs::Job;
use crate::panel::{ListLook, Panel, PanelOutcome, PanelRow, paint_backdrop, paint_list};
use crate::pointer::Hits;
use crate::stage::Stage;

pub struct ChannelsView {
    pub entries: Vec<LiveEntry>,
    job: Option<Job<Vec<LiveEntry>>>,
    pub loading: bool,
    sel: usize,
    hits: Hits,
    now: i64,
    signal: Option<tv_core::media::SignalReading>,
    signal_job: Option<Job<Option<tv_core::media::SignalReading>>>,
    signal_age: f32,
    pub signal_for: Option<MediaId>,
}

impl ChannelsView {
    pub fn new(env: &Env) -> ChannelsView {
        ChannelsView {
            entries: Vec::new(),
            job: Some(env.data.channels_job()),
            loading: true,
            sel: 0,
            hits: Hits::default(),
            now: crate::view_details::now_secs(),
            signal: None,
            signal_job: None,
            signal_age: 99.0,
            signal_for: None,
        }
    }

    pub fn with_entries(entries: Vec<LiveEntry>, now: i64) -> ChannelsView {
        ChannelsView {
            entries,
            job: None,
            loading: false,
            sel: 0,
            hits: Hits::default(),
            now,
            signal: None,
            signal_job: None,
            signal_age: 99.0,
            signal_for: None,
        }
    }

    pub fn focused_id(&self) -> Option<&MediaId> {
        self.entries.get(self.sel).map(|e| &e.item.id)
    }

    pub fn rows_at(&self, now: i64) -> Vec<PanelRow> {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let (cur, next) = crate::live::now_next(&e.guide, now);
                let enc = crate::live::is_encrypted(e);
                let detail = if enc {
                    "Encrypted, needs a card or subscription this box cannot read".to_string()
                } else {
                    match (cur, next) {
                        (Some(c), Some(n)) => format!(
                            "Now {}   Next {} {}",
                            c.title,
                            crate::ui::clock_hm(n.start_secs),
                            n.title
                        ),
                        (Some(c), None) => format!("Now {}", c.title),
                        (None, Some(n)) => {
                            format!("Next {} {}", crate::ui::clock_hm(n.start_secs), n.title)
                        }
                        (None, None) => String::new(),
                    }
                };
                PanelRow {
                    title: format!("{}   {}", crate::live::number_of(e, i), e.item.title),
                    detail,
                    value: String::new(),
                    dim: enc,
                    meter: (i == self.sel)
                        .then_some(self.signal.map(|s| s.quality))
                        .flatten(),
                    bad: false,
                }
            })
            .collect()
    }
}

impl Panel for ChannelsView {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        match key {
            Key::Back => PanelOutcome::Close,
            Key::Up => {
                self.sel = self.sel.saturating_sub(1);
                self.signal = None;
                self.signal_age = 99.0;
                PanelOutcome::None
            }
            Key::Down => {
                if self.sel + 1 < self.entries.len() {
                    self.sel += 1;
                }
                self.signal = None;
                self.signal_age = 99.0;
                PanelOutcome::None
            }
            Key::Select => match self.entries.get(self.sel) {
                Some(e) if !crate::live::is_encrypted(e) => PanelOutcome::Play(e.item.id.clone()),
                _ => PanelOutcome::None,
            },
            _ => PanelOutcome::None,
        }
    }

    fn step(&mut self, dt: f32, env: &Env) {
        if let Some(job) = &mut self.job
            && let Some(list) = job.poll()
        {
            self.entries = list;
            self.job = None;
            self.loading = false;
        } else if self.job.as_ref().is_some_and(|j| !j.is_pending()) {
            self.job = None;
            self.loading = false;
        }
        self.now = crate::view_details::now_secs();
        if let Some(j) = &mut self.signal_job {
            match j.poll() {
                Some(r) => {
                    self.signal = r;
                    self.signal_job = None;
                }
                None if !j.is_pending() => self.signal_job = None,
                None => {}
            }
        }
        self.signal_age += dt;
        if self.signal_job.is_none()
            && self.signal_age >= 2.0
            && let Some(id) = self.focused_id().cloned()
        {
            self.signal_age = 0.0;
            self.signal_job = Some(env.data.signal_job(id));
        }
    }

    fn paint(&mut self, _st: &mut Stage, p: &mut Painter, env: &Env) {
        paint_backdrop(p, env);
        let rows = self.rows_at(self.now);
        let header = self
            .signal
            .map(|s| (s.quality, crate::live::reading_text(&s)));
        let sub = if self.loading {
            "Loading channels".to_string()
        } else {
            format!("{} channels", self.entries.len())
        };
        paint_list(
            p,
            &mut self.hits,
            env,
            &ListLook {
                title: "Live TV",
                sub: &sub,
                header_meter: header.as_ref().map(|(q, t)| (*q, t.as_str())),
                rows: &rows,
                selected: self.sel,
            },
        );
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        if row < self.entries.len() {
            self.sel = row;
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        self.rows_at(self.now)
    }

    fn selected(&self) -> usize {
        self.sel
    }
}
