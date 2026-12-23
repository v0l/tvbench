use glass_bench_core::focus::Key;
use glass_bench_render::Painter;
use tv_core::media::{MediaId, MediaItem};

use crate::app::Env;
use crate::jobs::Job;
use crate::panel::{Panel, PanelOutcome, PanelRow, show_backdrop};
use crate::playback_options::{Planner, options_job, rows, summary};
use crate::stage::Stage;
use glass_bench_core::router::Hits;
use lumina_video_core::playback_plan::PlanOption;

pub const TITLE: &str = "Playback options";
pub const LOADING: &str = "Reading the file and this device";
pub const RETRY: &str = "Try again";

enum State {
    Loading(Job<Result<Vec<PlanOption>, String>>),
    Ready(Vec<PlanOption>),
    Failed(String),
}

pub struct PlaybackOptionsView {
    title: String,
    id: MediaId,
    planner: Planner,
    state: State,
    sel: usize,
    hits: Hits,
    list: crate::panel_list::PanelList,
}

impl PlaybackOptionsView {
    pub fn new(item: &MediaItem, play_id: MediaId, planner: Planner, env: &Env) -> Self {
        let mut v = PlaybackOptionsView {
            title: item.title.clone(),
            id: play_id,
            planner,
            state: State::Failed(String::new()),
            sel: 0,
            hits: crate::ui::hits(),
            list: crate::panel_list::PanelList::new(),
        };
        v.load(env);
        v
    }

    fn load(&mut self, env: &Env) {
        log::info!("panel playback options opened for {}", self.id);
        self.sel = 0;
        self.state = State::Loading(options_job(
            &env.data,
            self.planner.clone(),
            self.id.clone(),
            env.audio.preference,
            env.audio.speaker_limit(),
        ));
    }

    fn sub(&self) -> String {
        match &self.state {
            State::Loading(_) => format!("{}. {LOADING}", self.title),
            State::Ready(options) => format!("{}. {}", self.title, summary(options)),
            State::Failed(_) => format!("{}. The options could not be read", self.title),
        }
    }
}

impl Panel for PlaybackOptionsView {
    fn press(&mut self, key: Key, env: &Env) -> PanelOutcome {
        let n = self.rows().len();
        match key {
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Down if self.sel + 1 < n => self.sel += 1,
            Key::Select if matches!(self.state, State::Failed(_)) => self.load(env),
            _ => {}
        }
        PanelOutcome::None
    }

    fn step(&mut self, dt: f32, _env: &Env) {
        self.list.step(&self.hits, dt);
        if let State::Loading(job) = &mut self.state {
            match job.poll() {
                Some(Ok(options)) => self.state = State::Ready(options),
                Some(Err(why)) => self.state = State::Failed(why),
                None if !job.is_pending() => {
                    self.state = State::Failed("The check stopped before it finished".into())
                }
                None => {}
            }
        }
    }

    fn paint(&mut self, _st: &mut Stage, p: &mut Painter, env: &Env) {
        show_backdrop(p, env);
        let rows = self.rows();
        let sub = self.sub();
        self.list.paint(
            p,
            &mut self.hits,
            env,
            &crate::panel_list::ListLook::of(TITLE, &sub, &rows, self.sel),
        );
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        if row < self.rows().len() {
            self.sel = row;
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        match &self.state {
            State::Loading(_) => vec![PanelRow {
                title: LOADING.into(),
                detail: "This opens the stream once, it does not start playing".into(),
                dim: true,
                ..PanelRow::default()
            }],
            State::Ready(options) if options.is_empty() => vec![PanelRow {
                title: "Nothing to choose here".into(),
                detail: "The file has no video or audio track the app can read".into(),
                dim: true,
                ..PanelRow::default()
            }],
            State::Ready(options) => rows(options),
            State::Failed(why) => vec![PanelRow {
                title: RETRY.into(),
                detail: why.clone(),
                bad: true,
                ..PanelRow::default()
            }],
        }
    }

    fn selected(&self) -> usize {
        self.sel
    }

    fn busy(&self) -> bool {
        matches!(self.state, State::Loading(_))
    }
}
