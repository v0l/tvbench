use std::time::Duration;
use tv_core::media::MediaId;
use tv_core::provider::GuideProgress;
use tv_core::retry::{Backoff, Outcome};

use crate::data::Data;
use crate::jobs::Job;
use crate::live_prefs::LivePrefs;

pub const ONLY_IDLE_SECS: f32 = 10.0;
pub const AFTER_COMPLETE_SECS: f32 = 600.0;
pub const AFTER_REFUSED_SECS: f32 = 60.0;
pub const NEVER_SECS: f32 = 3600.0;

type StepResult = Result<Option<GuideProgress>, String>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuideView {
    pub enabled: bool,
    pub supported: bool,
    pub active: bool,
    pub done: usize,
    pub total: usize,
    pub last_complete: Option<i64>,
    pub generation: u64,
    pub note: String,
    pub next_services: Vec<String>,
}

impl GuideView {
    pub fn waiting(&self) -> bool {
        self.enabled && self.supported && self.last_complete.is_none()
    }

    pub fn empty_channel_text(&self, channel_key: &str) -> (String, String) {
        if self.waiting() {
            let total = self.total.max(1);
            let at = if self.total == 0 {
                0
            } else {
                (self.done + 1).min(total)
            };
            let progress = if self.total == 0 {
                "Loading the guide from the air".to_string()
            } else if self.next_services.iter().any(|s| s == channel_key) {
                format!("Reading this channel's transponder next, {at} of {total}")
            } else {
                format!(
                    "Loading: {at} of {}",
                    tv_core::count::counted(total, "transponder")
                )
            };
            ("No guide yet".to_string(), progress)
        } else {
            (
                "No guide data for this channel".to_string(),
                "Refresh the guide to read it from the air".to_string(),
            )
        }
    }

    pub fn line(&self, hm: impl Fn(i64) -> String) -> String {
        if !self.enabled || !self.supported {
            return String::new();
        }
        if self.active && self.total > 0 {
            let mut line = format!(
                "Guide updating, {} of {}",
                (self.done + 1).min(self.total),
                tv_core::count::counted(self.total, "transponder")
            );
            if let Some(t) = self.last_complete {
                line.push_str(&format!(", last complete {}", hm(t)));
            }
            return line;
        }
        if !self.note.is_empty() {
            return self.note.clone();
        }
        match self.last_complete {
            Some(t) => format!("Guide complete {}", hm(t)),
            None if self.total > 0 => {
                format!(
                    "Guide paused, {} of {}",
                    self.done,
                    tv_core::count::counted(self.total, "transponder")
                )
            }
            None => String::new(),
        }
    }
}

pub struct Conditions {
    pub watching: bool,
    pub other_tuner_use: bool,
    pub idle_secs: f32,
    pub hour: u32,
    pub prefs: LivePrefs,
    pub frame: Duration,
}

impl Conditions {
    fn allows(&self) -> bool {
        self.prefs.guide_background
            && !self.watching
            && !self.other_tuner_use
            && !self.prefs.in_quiet_hours(self.hour)
            && (!self.prefs.only_idle || self.idle_secs >= ONLY_IDLE_SECS)
    }
}

pub struct GuideWorker {
    job: Option<Job<StepResult>>,
    now_next: Option<Job<Result<usize, String>>>,
    backoff: Backoff,
    clock: Duration,
    frame: Duration,
    pub view: GuideView,
    pub steps_started: usize,
}

impl Default for GuideWorker {
    fn default() -> Self {
        GuideWorker {
            job: None,
            now_next: None,
            backoff: Backoff::new(Duration::from_secs_f32(AFTER_REFUSED_SECS))
                .with_idle(Duration::from_secs_f32(AFTER_REFUSED_SECS)),
            clock: Duration::ZERO,
            frame: Duration::ZERO,
            view: GuideView {
                supported: true,
                ..GuideView::default()
            },
            steps_started: 0,
        }
    }
}

impl GuideWorker {
    pub fn step(&mut self, dt: f32, data: &Data, c: &Conditions) {
        self.view.enabled = c.prefs.guide_background;
        self.poll_now_next();
        if !c.allows() {
            if self.job.take().is_some() {
                log::info!("guide worker paused, watching {}", c.watching);
                self.view.active = false;
                self.view.note = if c.watching {
                    "Guide paused while you watch".to_string()
                } else {
                    String::new()
                };
            }
            return;
        }
        self.clock += Duration::from_secs_f32(dt.max(0.0));
        self.frame = c.frame;
        self.poll_step();
        if self.job.is_some() || !self.view.supported {
            return;
        }
        if !self.backoff.is_ready(self.clock) {
            return;
        }
        self.view.note.clear();
        self.view.active = true;
        self.steps_started += 1;
        log::debug!("guide worker step {} starts", self.steps_started);
        self.job = Some(data.guide_step_job(Vec::new()));
    }

    pub fn note_tune(&mut self, data: &Data, id: &MediaId) {
        if self.now_next.is_none() {
            self.now_next = Some(data.now_next_job(id.clone()));
        }
    }

    fn poll_now_next(&mut self) {
        let Some(job) = &mut self.now_next else {
            return;
        };
        match job.poll() {
            Some(Ok(n)) => {
                self.now_next = None;
                if n > 0 {
                    self.view.generation += 1;
                }
            }
            Some(Err(e)) => {
                log::debug!("now and next read failed: {e}");
                self.now_next = None
            }
            None if !job.is_pending() => self.now_next = None,
            None => {}
        }
    }

    fn rearm(&mut self, outcome: Outcome) {
        self.backoff.rearm(outcome, self.clock, self.frame);
    }

    fn poll_step(&mut self) {
        let Some(job) = &mut self.job else {
            return;
        };
        match job.poll() {
            Some(Ok(Some(p))) => {
                log::info!(
                    "guide step: {} of {}, {} events read{}",
                    p.done,
                    tv_core::count::counted(p.total, "transponder"),
                    p.events_read,
                    if p.complete { ", cycle complete" } else { "" }
                );
                self.job = None;
                self.view.active = false;
                self.view.done = p.done;
                self.view.total = p.total;
                self.view.next_services = p.next_services.clone();
                if p.events_read > 0 {
                    self.view.generation += 1;
                }
                self.view.last_complete = p.last_complete;
                if p.complete {
                    self.view.done = p.total;
                    self.rearm(Outcome::Wait(Duration::from_secs_f32(AFTER_COMPLETE_SECS)));
                } else if p.total == 0 {
                    self.rearm(Outcome::Empty);
                } else {
                    self.rearm(Outcome::Wait(Duration::ZERO));
                }
            }
            Some(Ok(None)) => {
                log::info!("guide worker: no tuner source supports a background guide");
                self.job = None;
                self.view.active = false;
                self.view.supported = false;
                self.rearm(Outcome::Wait(Duration::from_secs_f32(NEVER_SECS)));
            }
            Some(Err(e)) => {
                log::warn!("guide step refused: {e}");
                self.job = None;
                self.view.active = false;
                self.view.note = e;
                self.rearm(Outcome::Failed);
            }
            None if !job.is_pending() => {
                self.job = None;
                self.view.active = false;
            }
            None => {}
        }
    }

    pub fn yield_tuner(&mut self) {
        if self.job.take().is_some() {
            log::info!("guide worker yields the tuner to playback");
            self.view.active = false;
            self.view.note = "Guide paused while you watch".to_string();
        }
    }

    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn reading_now_next(&self) -> bool {
        self.now_next.is_some()
    }
}

#[cfg(test)]
pub(crate) fn delay_after(result: StepResult, frame: Duration) -> Duration {
    let mut w = GuideWorker {
        frame,
        job: Some(Job::ready(result)),
        ..GuideWorker::default()
    };
    w.poll_step();
    w.backoff.remaining(w.clock)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_minute(result: impl Fn() -> StepResult) -> usize {
        let frame = Duration::from_micros(16_667);
        let mut w = GuideWorker {
            frame,
            ..GuideWorker::default()
        };
        let mut starts = 0;
        while w.clock < Duration::from_secs(60) {
            w.clock += frame;
            if w.job.is_none() && w.backoff.is_ready(w.clock) {
                starts += 1;
                w.job = Some(Job::ready(result()));
            }
            w.poll_step();
        }
        starts
    }

    fn empty_plan() -> StepResult {
        Ok(Some(GuideProgress::default()))
    }

    #[test]
    fn an_empty_plan_waits_the_idle_delay_instead_of_restarting_every_frame() {
        let starts = run_minute(empty_plan);
        assert!(starts <= 2, "{starts} steps in a minute");
    }

    #[test]
    fn a_refused_step_backs_off_and_no_source_waits_an_hour() {
        let starts = run_minute(|| Err("no signal".into()));
        assert!(starts <= 2, "{starts} steps in a minute");
        let starts = run_minute(|| Ok(None));
        assert_eq!(starts, 1);
    }

    #[test]
    fn a_cycle_with_transponders_left_continues_at_frame_pace() {
        let progress = || {
            Ok(Some(GuideProgress {
                done: 1,
                total: 5,
                ..GuideProgress::default()
            }))
        };
        let starts = run_minute(progress);
        assert!(starts > 100);
    }

    #[test]
    fn the_empty_text_says_when_this_channels_transponder_is_next() {
        let v = GuideView {
            enabled: true,
            supported: true,
            done: 3,
            total: 210,
            next_services: vec!["a".into()],
            ..GuideView::default()
        };
        assert_eq!(
            v.empty_channel_text("b").1,
            "Loading: 4 of 210 transponders"
        );
        assert!(
            v.empty_channel_text("a")
                .1
                .starts_with("Reading this channel's transponder next")
        );
        let off = GuideView {
            enabled: false,
            ..v
        };
        assert_eq!(
            off.empty_channel_text("a").0,
            "No guide data for this channel"
        );
    }
}
