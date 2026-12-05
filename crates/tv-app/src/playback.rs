use tv_core::media::{MediaId, MediaItem, Stream};

use crate::data::Data;
use crate::jobs::Job;
use crate::player::{Player, PlayerEvent, Track};

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Starting,
    Playing,
    Paused,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: MediaId,
    pub title: String,
    pub position: f64,
    pub duration: f64,
    pub phase: Phase,
    pub audio: Vec<Track>,
    pub subs: Vec<Track>,
    pub chapters: Vec<crate::player::ChapterMark>,
    pub variants: Vec<crate::player::QualityVariant>,
    pub selected_variant: Option<u32>,
    pub buffering: i32,
    pub last_report: f64,
}

type StartJob = Job<Result<(MediaItem, Stream), String>>;

pub struct Playback {
    pub player: Box<dyn Player>,
    pub fake: Option<std::sync::Arc<std::sync::Mutex<crate::player::FakePlayer>>>,
    pub session: Option<Session>,
    pub report_every_secs: f64,
    pending: Option<StartJob>,
    started: bool,
    failure: Option<String>,
}

pub const FINISHED_FRACTION: f64 = 0.92;

pub fn should_mark_finished(position: f64, duration: f64, reached_end: bool) -> bool {
    reached_end || (duration > 0.0 && position / duration >= FINISHED_FRACTION)
}

impl Playback {
    pub fn new(player: Box<dyn Player>) -> Playback {
        Playback {
            player,
            fake: None,
            session: None,
            report_every_secs: 10.0,
            pending: None,
            started: false,
            failure: None,
        }
    }

    pub fn with_fake() -> Playback {
        let shared =
            std::sync::Arc::new(std::sync::Mutex::new(crate::player::FakePlayer::default()));
        let mut pb = Playback::new(Box::new(crate::player::SharedFake(shared.clone())));
        pb.fake = Some(shared);
        pb
    }

    pub fn push_event(&self, e: PlayerEvent) {
        if let Some(f) = &self.fake {
            f.lock().unwrap().queue.push(e);
        }
    }

    pub fn is_active(&self) -> bool {
        self.session
            .as_ref()
            .map(|s| s.phase != Phase::Idle)
            .unwrap_or(false)
    }

    pub fn is_resolving(&self) -> bool {
        self.pending.is_some()
    }

    pub fn play(&mut self, data: &Data, id: &MediaId) {
        self.stop(data);
        self.failure = None;
        self.started = false;
        self.session = Some(Session {
            id: id.clone(),
            title: String::new(),
            position: 0.0,
            duration: 0.0,
            phase: Phase::Starting,
            audio: Vec::new(),
            subs: Vec::new(),
            chapters: Vec::new(),
            variants: Vec::new(),
            selected_variant: None,
            buffering: 100,
            last_report: 0.0,
        });
        self.pending = Some(data.play_job(id.clone()));
    }

    pub fn take_failure(&mut self) -> Option<String> {
        let f = self.failure.take();
        if f.is_some() {
            self.session = None;
            self.pending = None;
            self.started = false;
            self.player.stop();
        }
        f
    }

    fn fail(&mut self, e: String) {
        if let Some(s) = self.session.as_mut() {
            s.phase = Phase::Failed(e.clone());
        }
        self.failure = Some(e);
    }

    fn resolved(&mut self, item: MediaItem, stream: Stream) {
        let start = stream.resume_secs;
        let Some(s) = self.session.as_mut() else {
            return;
        };
        s.title = item.title.clone();
        s.duration = item.runtime_secs.unwrap_or(0) as f64;
        s.position = start as f64;
        s.last_report = start as f64;
        match self.player.start(&stream.url, start) {
            Ok(()) => self.started = true,
            Err(e) => self.fail(e),
        }
    }

    pub fn tick(&mut self, data: &Data) -> bool {
        if let Some(job) = &mut self.pending {
            match job.poll() {
                Some(Ok((item, stream))) => {
                    self.pending = None;
                    self.resolved(item, stream);
                }
                Some(Err(e)) => {
                    self.pending = None;
                    self.fail(e);
                }
                None if !job.is_pending() => {
                    self.pending = None;
                    self.fail("the source did not answer".into());
                }
                None => {}
            }
        }
        if !self.started {
            return false;
        }
        let events = self.player.poll();
        let mut ended = None;
        let mut failed = None;
        {
            let Some(s) = self.session.as_mut() else {
                return false;
            };
            for e in events {
                match e {
                    PlayerEvent::Position(p) => {
                        s.position = p;
                        if s.phase == Phase::Starting {
                            s.phase = Phase::Playing;
                        }
                    }
                    PlayerEvent::Duration(d) => s.duration = d,
                    PlayerEvent::Paused(p) => {
                        s.phase = if p { Phase::Paused } else { Phase::Playing }
                    }
                    PlayerEvent::Tracks(t) => {
                        s.audio = t.iter().filter(|x| x.kind == "audio").cloned().collect();
                        s.subs = t.iter().filter(|x| x.kind == "sub").cloned().collect();
                    }
                    PlayerEvent::Chapters(c) => s.chapters = c,
                    PlayerEvent::Variants(v, selected) => {
                        s.variants = v;
                        s.selected_variant = selected;
                    }
                    PlayerEvent::Buffering(p) => s.buffering = p,
                    PlayerEvent::Ended { finished } => ended = Some(finished),
                    PlayerEvent::Exited => {
                        if ended.is_none() {
                            ended = Some(false)
                        }
                    }
                    PlayerEvent::Failed(e) => failed = Some(e),
                }
            }
            if ended.is_none()
                && failed.is_none()
                && (s.position - s.last_report).abs() >= self.report_every_secs
            {
                s.last_report = s.position;
                data.report(&s.id, s.position as u32, false);
            }
        }
        if let Some(e) = failed {
            self.fail(e);
            return false;
        }
        if let Some(reached_end) = ended {
            let s = self.session.take().unwrap();
            self.started = false;
            let finished = should_mark_finished(s.position, s.duration, reached_end);
            data.report(&s.id, s.position as u32, finished);
            return true;
        }
        false
    }

    pub fn stop(&mut self, data: &Data) {
        self.pending = None;
        let started = std::mem::replace(&mut self.started, false);
        if let Some(s) = self.session.take() {
            self.player.stop();
            if started {
                let finished = should_mark_finished(s.position, s.duration, false);
                data.report(&s.id, s.position as u32, finished);
            }
        }
    }

    pub fn dismiss_failure(&mut self) {
        if matches!(
            self.session.as_ref().map(|s| &s.phase),
            Some(Phase::Failed(_))
        ) {
            self.session = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::default_registry;
    use std::time::{Duration, Instant};
    use tv_core::provider::Ctx;

    fn data() -> Data {
        Data::new(default_registry())
    }

    fn movie(d: &Data, id: &str) -> MediaItem {
        d.reporter.flush();
        let p = d.registry.get("demo").unwrap();
        pollster::block_on(
            p.details()
                .unwrap()
                .details(&Ctx::default(), &MediaId::new("demo", id)),
        )
        .unwrap()
        .item
    }

    fn resume_of(d: &Data, id: &str) -> Option<u32> {
        movie(d, id).resume_secs
    }

    fn until_started(pb: &mut Playback, d: &Data) {
        let t = Instant::now();
        while pb.is_resolving() && t.elapsed() < Duration::from_secs(5) {
            pb.tick(d);
            std::thread::sleep(Duration::from_millis(2));
        }
        pb.tick(d);
    }

    #[test]
    fn chapters_variants_and_buffering_reach_the_session() {
        use crate::player::{ChapterMark, QualityVariant};
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "movie-1"));
        until_started(&mut pb, &d);
        pb.push_event(PlayerEvent::Chapters(vec![
            ChapterMark {
                start_secs: 0.0,
                title: Some("Opening".into()),
            },
            ChapterMark {
                start_secs: 600.0,
                title: None,
            },
        ]));
        pb.push_event(PlayerEvent::Variants(
            vec![QualityVariant {
                index: 0,
                bitrate: 8_000_000,
                width: Some(1920),
                height: Some(1080),
            }],
            Some(0),
        ));
        pb.push_event(PlayerEvent::Buffering(37));
        pb.tick(&d);
        let s = pb.session.as_ref().unwrap();
        assert_eq!(s.chapters.len(), 2);
        assert_eq!(s.chapters[0].title.as_deref(), Some("Opening"));
        assert_eq!(s.variants[0].height, Some(1080));
        assert_eq!(s.selected_variant, Some(0));
        assert_eq!(s.buffering, 37);
    }

    #[test]
    fn the_widened_player_controls_reach_the_backend() {
        use crate::player::Aspect;
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "movie-1"));
        until_started(&mut pb, &d);
        pb.player.seek_to(120.0);
        pb.player.set_volume(35);
        pb.player.set_muted(true);
        pb.player.set_speed(1.5);
        pb.player.set_aspect(Aspect::Fill);
        pb.player.set_variant(Some(2));
        let actions = pb.fake.as_ref().unwrap().lock().unwrap().actions.clone();
        assert_eq!(
            actions,
            [
                "seek_to 120",
                "volume 35",
                "muted true",
                "speed 1.5",
                "aspect Fill",
                "variant Some(2)"
            ]
        );
    }

    #[test]
    fn resume_position_is_passed_to_the_player() {
        let d = data();
        let mut pb = Playback::with_fake();
        let id = MediaId::new("demo", "movie-1");
        assert_eq!(movie(&d, "movie-1").resume_secs, Some(41 * 60));
        pb.play(&d, &id);
        assert_eq!(pb.session.as_ref().unwrap().phase, Phase::Starting);
        until_started(&mut pb, &d);
        let started = pb.fake.as_ref().unwrap().lock().unwrap().started.clone();
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].1, 41 * 60);
        assert!(!pb.session.as_ref().unwrap().title.is_empty());
    }

    #[test]
    fn play_returns_before_the_source_answers() {
        let d = data();
        let mut pb = Playback::with_fake();
        let t = Instant::now();
        pb.play(&d, &MediaId::new("demo", "movie-1"));
        assert!(t.elapsed() < Duration::from_millis(40));
        assert!(pb.is_active());
    }

    #[test]
    fn progress_is_reported_back_while_playing_and_on_exit() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.report_every_secs = 5.0;
        pb.play(&d, &MediaId::new("demo", "movie-2"));
        until_started(&mut pb, &d);
        pb.push_event(PlayerEvent::Duration(5000.0));
        pb.push_event(PlayerEvent::Position(1.0));
        pb.tick(&d);
        assert_eq!(pb.session.as_ref().unwrap().phase, Phase::Playing);
        assert_eq!(resume_of(&d, "movie-2"), None);
        pb.push_event(PlayerEvent::Position(30.0));
        pb.tick(&d);
        assert_eq!(resume_of(&d, "movie-2"), Some(30));
        pb.push_event(PlayerEvent::Position(44.0));
        pb.push_event(PlayerEvent::Ended { finished: false });
        assert!(pb.tick(&d));
        assert_eq!(resume_of(&d, "movie-2"), Some(44));
        assert!(!pb.is_active());
    }

    #[test]
    fn reaching_the_end_marks_watched_and_clears_resume() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "movie-3"));
        until_started(&mut pb, &d);
        pb.push_event(PlayerEvent::Duration(100.0));
        pb.push_event(PlayerEvent::Position(99.0));
        pb.push_event(PlayerEvent::Ended { finished: true });
        pb.tick(&d);
        let after = movie(&d, "movie-3");
        assert!(after.watched);
        assert_eq!(after.resume_secs, None);
    }

    #[test]
    fn stopping_near_the_end_counts_as_finished() {
        assert!(should_mark_finished(95.0, 100.0, false));
        assert!(!should_mark_finished(50.0, 100.0, false));
        assert!(should_mark_finished(1.0, 100.0, true));
        assert!(!should_mark_finished(10.0, 0.0, false));
    }

    #[test]
    fn a_missing_player_is_reported_as_a_failure_state() {
        struct Broken;
        impl Player for Broken {
            fn start(&mut self, _: &str, _: u32) -> Result<(), String> {
                Err("mpv is not installed".into())
            }
            fn toggle_pause(&mut self) {}
            fn seek(&mut self, _: f64) {}
            fn set_audio(&mut self, _: i64) {}
            fn set_subtitle(&mut self, _: Option<i64>) {}
            fn stop(&mut self) {}
            fn poll(&mut self) -> Vec<PlayerEvent> {
                Vec::new()
            }
            fn is_running(&self) -> bool {
                false
            }
        }
        let d = data();
        let mut pb = Playback::new(Box::new(Broken));
        pb.play(&d, &MediaId::new("demo", "movie-1"));
        until_started(&mut pb, &d);
        assert_eq!(
            pb.session.as_ref().unwrap().phase,
            Phase::Failed("mpv is not installed".into())
        );
        assert_eq!(pb.take_failure().as_deref(), Some("mpv is not installed"));
        assert!(pb.session.is_none());
    }

    #[test]
    fn an_unknown_item_fails_without_starting_the_player() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "nope"));
        until_started(&mut pb, &d);
        assert!(pb.take_failure().is_some());
        assert!(pb.fake.as_ref().unwrap().lock().unwrap().started.is_empty());
    }
}
