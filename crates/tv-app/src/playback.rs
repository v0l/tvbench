use tv_core::media::{MediaId, MediaItem};

use crate::data::Data;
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
    pub last_report: f64,
}

pub struct Playback {
    pub player: Box<dyn Player>,
    pub fake: Option<std::sync::Arc<std::sync::Mutex<crate::player::FakePlayer>>>,
    pub session: Option<Session>,
    pub report_every_secs: f64,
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

    pub fn play(&mut self, data: &Data, item: &MediaItem) -> Result<(), String> {
        let stream = data.first_stream(&item.id).map_err(|e| e.to_string())?;
        let start = stream.resume_secs;
        let mut s = Session {
            id: item.id.clone(),
            title: item.title.clone(),
            position: start as f64,
            duration: item.runtime_secs.unwrap_or(0) as f64,
            phase: Phase::Starting,
            audio: Vec::new(),
            subs: Vec::new(),
            last_report: start as f64,
        };
        match self.player.start(&stream.url, start) {
            Ok(()) => {
                self.session = Some(s);
                Ok(())
            }
            Err(e) => {
                s.phase = Phase::Failed(e.clone());
                self.session = Some(s);
                Err(e)
            }
        }
    }

    pub fn tick(&mut self, data: &Data) -> bool {
        let events = self.player.poll();
        let mut ended = None;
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
                    PlayerEvent::Ended { finished } => ended = Some(finished),
                    PlayerEvent::Exited => {
                        if ended.is_none() {
                            ended = Some(false)
                        }
                    }
                }
            }
            if ended.is_none() && (s.position - s.last_report).abs() >= self.report_every_secs {
                s.last_report = s.position;
                let _ = data.report(&s.id, s.position as u32, false);
            }
        }
        if let Some(reached_end) = ended {
            let s = self.session.take().unwrap();
            let finished = should_mark_finished(s.position, s.duration, reached_end);
            let _ = data.report(&s.id, s.position as u32, finished);
            return true;
        }
        false
    }

    pub fn stop(&mut self, data: &Data) {
        if let Some(s) = self.session.take() {
            self.player.stop();
            let finished = should_mark_finished(s.position, s.duration, false);
            let _ = data.report(&s.id, s.position as u32, finished);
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
    use tv_core::provider::Ctx;

    fn data() -> Data {
        Data::new(default_registry())
    }

    fn movie(d: &Data, id: &str) -> MediaItem {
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

    #[test]
    fn resume_position_is_passed_to_the_player() {
        let d = data();
        let mut pb = Playback::with_fake();
        let m = movie(&d, "movie-1");
        assert_eq!(m.resume_secs, Some(41 * 60));
        pb.play(&d, &m).unwrap();
        assert_eq!(pb.session.as_ref().unwrap().phase, Phase::Starting);
    }

    #[test]
    fn progress_is_reported_back_while_playing_and_on_exit() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.report_every_secs = 5.0;
        let m = movie(&d, "movie-2");
        pb.play(&d, &m).unwrap();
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
        let m = movie(&d, "movie-3");
        pb.play(&d, &m).unwrap();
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
        let m = movie(&d, "movie-1");
        assert!(pb.play(&d, &m).is_err());
        assert_eq!(
            pb.session.as_ref().unwrap().phase,
            Phase::Failed("mpv is not installed".into())
        );
        pb.dismiss_failure();
        assert!(pb.session.is_none());
    }
}
