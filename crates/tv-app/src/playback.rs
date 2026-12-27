use std::time::{Duration, Instant};

use tv_core::media::{MediaId, MediaItem, Stream};
use tv_core::playback::{
    PlayReport, QualityOptions, Segment, SegmentKind, StreamInfo, Trickplay, segment_at,
};

use crate::data::{Data, Extras, SessionPhase};
use crate::jobs::Job;
use crate::player::Player;
use lumina_video_core::player_api::{PlayerEvent, Track};

pub const EXTERNAL_SUB_BASE: i64 = 1000;

#[derive(Clone, Debug, PartialEq)]
pub struct ExternalSub {
    pub id: i64,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub embedded: bool,
}

fn description_swap(tracks: &[Track]) -> Option<i64> {
    let chosen = tracks.iter().find(|t| t.selected)?;
    if !chosen.description {
        return None;
    }
    let wanted = lumina_video_core::audio_policy::wanted_language();
    let at = lumina_video_core::audio_desc::main_track(
        tracks,
        |t| t.description,
        |t| match (&wanted, &t.lang) {
            (Some(w), Some(l)) => lumina_video_core::media_info::same_language(w, l),
            _ => false,
        },
        |t| t.unavailable.is_none(),
    )?;
    Some(tracks[at].id)
}

pub(crate) fn external_subs(tracks: Option<&tv_core::playback::TrackList>) -> Vec<ExternalSub> {
    let Some(list) = tracks else {
        return Vec::new();
    };
    list.subtitles
        .iter()
        .filter(|t| !t.text_based || t.url.is_some())
        .enumerate()
        .map(|(i, t)| ExternalSub {
            id: EXTERNAL_SUB_BASE + i as i64,
            lang: t.language.clone(),
            title: t.title.clone(),
            url: t.url.clone().filter(|_| t.text_based),
            embedded: !t.external,
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Starting,
    Playing,
    Paused,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flow {
    Smooth,
    Buffering(i32),
    Stalled,
    Switching,
    Recovering(u32),
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: MediaId,
    pub title: String,
    pub position: f64,
    pub duration: f64,
    pub phase: Phase,
    pub live: bool,
    pub audio_only: bool,
    pub audio: Vec<Track>,
    pub subs: Vec<Track>,
    pub external_subs: Vec<ExternalSub>,
    pub chapters: Vec<lumina_video_core::player_api::ChapterMark>,
    pub variants: Vec<lumina_video_core::player_api::QualityVariant>,
    pub selected_variant: Option<u32>,
    pub buffering: i32,
    pub last_report: f64,
    pub flow: Flow,
    pub quality: Option<QualityOptions>,
    pub segments: Vec<Segment>,
    pub trickplay: Option<Trickplay>,
    pub next: Option<MediaItem>,
    pub countdown: Option<f64>,
    pub stream_info: Option<StreamInfo>,
    pub container: Option<String>,
    pub synopsis: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub episode_title: Option<String>,
}

impl Session {
    pub fn offered_subs(&self) -> impl Iterator<Item = &ExternalSub> {
        let carried = !self.subs.is_empty();
        self.external_subs
            .iter()
            .filter(move |e| !(e.embedded && e.url.is_some() && carried))
    }
}

type StartJob = Job<crate::data::PlayStart>;
type SwitchJob = Job<Result<(Stream, StreamInfo), String>>;

struct Switch {
    job: SwitchJob,
    option: String,
    resume_at: u32,
}

pub fn autoplay_target(name: &str) -> Option<(&str, u32)> {
    let rest = name.strip_prefix("url ")?.trim();
    let (url, start) = match rest.rsplit_once(" start=") {
        Some((url, secs)) => (url.trim(), secs.trim().parse().ok()?),
        None => (rest, 0),
    };
    url.contains("://").then_some((url, start))
}

pub fn autoplay_preference(
    name: &str,
) -> Option<lumina_video_core::audio_policy::OutputPreference> {
    lumina_video_core::audio_policy::OutputPreference::from_label(
        name.strip_prefix("pref ")?.trim(),
    )
}

pub fn autoplay_audio_track(name: &str) -> Option<i64> {
    name.strip_prefix("audio ")?.trim().parse().ok()
}

pub struct Playback {
    pub player: Box<dyn Player>,
    pub last_poll_ms: f32,
    pub fake: Option<std::sync::Arc<std::sync::Mutex<crate::player::FakePlayer>>>,
    pub session: Option<Session>,
    pub report_every_secs: f64,
    pub stall_after_secs: f64,
    pub countdown_secs: f64,
    pub max_retries: u32,
    pub autoplay: bool,
    pending: Option<StartJob>,
    extras: Option<Job<Extras>>,
    switch: Option<Switch>,
    started: bool,
    failure: Option<String>,
    notice: Option<String>,
    last_failure: Option<String>,
    software_note: Option<String>,
    audio_settled: bool,
    attempts: Option<lumina_video_core::decode_attempts::Attempts>,
    attempt_started: Option<Instant>,
    need_hint: Option<lumina_video_core::decode_attempts::StreamNeed>,
    decode_memory: lumina_video_core::decode_attempts::FailureMemory,
    url: Option<String>,
    first_frame: bool,
    has_played: bool,
    retries: u32,
    buffering_since: Option<Instant>,
    last_tick: Option<Instant>,
    autoplay_ready: Option<MediaId>,
    countdown_cancelled: bool,
    pub play_report: Option<PlayReport>,
    report_job: Option<Job<PlayReport>>,
    report_age: f64,
    pub zap: lumina_video_core::metrics::zap_stages::ZapStages,
    pub signal: Option<tv_core::media::SignalReading>,
    signal_job: Option<Job<Option<tv_core::media::SignalReading>>>,
    signal_age: f64,
}

pub const FINISHED_FRACTION: f64 = 0.92;
pub const REPORT_EVERY_SECS: f64 = 5.0;

pub fn should_mark_finished(position: f64, duration: f64, reached_end: bool) -> bool {
    reached_end || (duration > 0.0 && position / duration >= FINISHED_FRACTION)
}

fn session_finished(s: &Session, reached_end: bool) -> bool {
    should_mark_finished(s.position, s.duration, reached_end)
        || s.countdown.is_some()
        || segment_at(&s.segments, SegmentKind::Credits, s.position).is_some()
}

impl Playback {
    pub fn new(player: Box<dyn Player>) -> Playback {
        Playback {
            last_poll_ms: 0.0,
            player,
            fake: None,
            session: None,
            report_every_secs: 10.0,
            stall_after_secs: 8.0,
            countdown_secs: 10.0,
            max_retries: 3,
            autoplay: true,
            pending: None,
            extras: None,
            switch: None,
            started: false,
            failure: None,
            notice: None,
            last_failure: None,
            software_note: None,
            audio_settled: false,
            attempts: None,
            attempt_started: None,
            need_hint: None,
            decode_memory: lumina_video_core::decode_attempts::FailureMemory::new(),
            url: None,
            first_frame: false,
            has_played: false,
            retries: 0,
            buffering_since: None,
            last_tick: None,
            autoplay_ready: None,
            countdown_cancelled: false,
            play_report: None,
            report_job: None,
            report_age: f64::MAX,
            zap: Default::default(),
            signal: None,
            signal_job: None,
            signal_age: f64::MAX,
        }
    }

    pub fn want_signal(&mut self, data: &Data, dt: f64) {
        if let Some(job) = self.signal_job.as_mut() {
            match job.poll() {
                Some(r) => {
                    self.signal_job = None;
                    if r.is_some() {
                        self.signal = r;
                    }
                }
                None if !job.is_pending() => self.signal_job = None,
                None => {}
            }
            return;
        }
        self.signal_age += dt;
        let live = self.session.as_ref().is_some_and(|s| s.live);
        if !live || self.signal_age < 2.0 {
            return;
        }
        let Some(s) = self.session.as_ref() else {
            return;
        };
        self.signal_age = 0.0;
        self.signal_job = Some(data.signal_job(s.id.clone()));
    }

    pub fn set_report(&mut self, report: PlayReport) {
        self.play_report = Some(report);
        self.report_job = None;
        self.report_age = 0.0;
    }

    pub fn source_url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    pub fn want_report(&mut self, data: &Data, dt: f64) {
        self.report_age += dt;
        if self.report_job.is_some() || self.report_age < REPORT_EVERY_SECS {
            return;
        }
        let Some(s) = self.session.as_ref() else {
            return;
        };
        self.report_age = 0.0;
        self.report_job = Some(data.play_report_job(s.id.clone()));
    }

    fn poll_report(&mut self) {
        let Some(job) = self.report_job.as_mut() else {
            return;
        };
        match job.poll() {
            Some(r) => {
                self.report_job = None;
                self.play_report = Some(r);
            }
            None if !job.is_pending() => self.report_job = None,
            None => {}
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

    pub fn is_switching(&self) -> bool {
        self.switch.is_some()
    }

    pub fn extras_pending(&self) -> bool {
        self.extras.is_some()
    }

    pub fn play(&mut self, data: &Data, id: &MediaId) {
        self.play_with(data, id, None);
    }

    pub fn play_with(&mut self, data: &Data, id: &MediaId, option: Option<String>) {
        self.stop(data);
        self.failure = None;
        self.last_failure = None;
        self.software_note = None;
        self.audio_settled = false;
        self.attempts = None;
        self.attempt_started = None;
        let _ = self.player.pin_decoder(None);
        self.started = false;
        self.url = None;
        self.first_frame = false;
        self.has_played = false;
        self.retries = 0;
        self.buffering_since = None;
        self.last_tick = None;
        self.autoplay_ready = None;
        self.countdown_cancelled = false;
        self.play_report = None;
        self.report_job = None;
        self.report_age = f64::MAX;
        self.zap = lumina_video_core::metrics::zap_stages::ZapStages::begin(Instant::now());
        self.signal = None;
        self.signal_job = None;
        self.signal_age = f64::MAX;
        self.session = Some(Session {
            id: id.clone(),
            title: String::new(),
            position: 0.0,
            duration: 0.0,
            phase: Phase::Starting,
            live: false,
            audio_only: false,
            audio: Vec::new(),
            subs: Vec::new(),
            external_subs: Vec::new(),
            chapters: Vec::new(),
            variants: Vec::new(),
            selected_variant: None,
            buffering: 100,
            last_report: 0.0,
            flow: Flow::Smooth,
            quality: None,
            segments: Vec::new(),
            trickplay: None,
            next: None,
            countdown: None,
            stream_info: None,
            container: None,
            synopsis: None,
            season: None,
            episode: None,
            episode_title: None,
        });
        self.pending = Some(data.play_job_with(id.clone(), option));
        self.extras = Some(data.extras_job(id.clone()));
        log::info!("playback open {}", id.provider);
        log::debug!("playback open {id:?}");
    }

    pub fn play_url(&mut self, data: &Data, url: &str, title: &str, resume_secs: u32) {
        let id = MediaId::new("url", url);
        self.play_with(data, &id, None);
        self.pending = None;
        self.extras = None;
        let item = MediaItem::new(id, tv_core::media::MediaKind::Movie, title);
        let stream = Stream {
            url: url.to_string(),
            headers: Vec::new(),
            container: None,
            audio: Vec::new(),
            subtitles: Vec::new(),
            chapters: Vec::new(),
            resume_secs,
            colour: None,
            live: false,
            audio_only: false,
        };
        self.resolved(data, item, stream, None);
    }

    pub fn take_failure(&mut self) -> Option<String> {
        let f = self.failure.take();
        if f.is_some() {
            self.session = None;
            self.pending = None;
            self.extras = None;
            self.switch = None;
            self.started = false;
            self.player.stop();
        }
        f
    }

    pub fn take_autoplay(&mut self) -> Option<MediaId> {
        self.autoplay_ready.take()
    }

    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    fn refuse_switch(&mut self, why: &str) {
        let Some(sw) = self.switch.take() else {
            return;
        };
        let label = self
            .session
            .as_ref()
            .and_then(|s| s.quality.as_ref())
            .and_then(|q| q.options.iter().find(|o| o.id == sw.option))
            .map_or_else(|| sw.option.clone(), |o| o.label.clone());
        let why = tv_core::redact::hide_urls(why);
        log::warn!("quality {} not opened: {why}", sw.option);
        self.notice = Some(format!("Cannot switch to {label}: {why}"));
        crate::wake::notify();
    }

    fn fail(&mut self, e: String) {
        crate::wake::notify();
        let mut e = tv_core::redact::hide_urls(&e);
        let transcoding = self
            .session
            .as_ref()
            .and_then(|s| s.stream_info.as_ref())
            .is_some_and(|i| i.method == tv_core::playback::PlayMethod::Transcode);
        if transcoding {
            e = format!("The server could not transcode this: {e}");
        }
        log::error!("playback failed: {e}");
        if let Some(s) = self.session.as_mut() {
            s.phase = Phase::Failed(e.clone());
        }
        self.last_failure = Some(e.clone());
        self.failure = Some(e);
    }

    pub fn last_failure(&self) -> Option<&str> {
        self.last_failure.as_deref()
    }

    pub fn software_note(&self) -> Option<&str> {
        self.software_note.as_deref().filter(|_| self.has_played)
    }

    pub fn decoder_attempts(&self) -> Option<lumina_video_core::decode_attempts::AttemptsView> {
        self.attempts.as_ref().map(|a| a.view())
    }

    fn trace_attempts(&self) {
        if let Some(a) = &self.attempts {
            for row in a.rows() {
                log::info!("decoder attempt: {}", row.value_line());
            }
            if let Some(verdict) = a.verdict() {
                log::info!("decoder result: {verdict}");
            }
        }
    }

    fn plan_attempts(&mut self) {
        self.attempts = None;
        self.attempt_started = None;
        let need = self.need_hint.clone();
        let Some(need) = need else {
            return;
        };
        let options = self.player.decode_options(&need);
        if options.candidates.is_empty() {
            return;
        }
        self.attempts = Some(lumina_video_core::decode_attempts::Attempts::plan(
            need,
            options,
            &mut self.decode_memory,
        ));
    }

    fn start_next_candidate(&mut self, url: &str, at: u32) -> bool {
        loop {
            let Some(attempts) = self.attempts.as_mut() else {
                return false;
            };
            let Some(candidate) = attempts.advance() else {
                return false;
            };
            self.attempt_started = None;
            if let Err(e) = self.player.pin_decoder(Some(&candidate)) {
                attempts.fail(
                    lumina_video_core::decode_attempts::FailureKind::InitFailed,
                    &e,
                    &mut self.decode_memory,
                );
                continue;
            }
            let started = if self.session.as_ref().is_some_and(|s| s.audio_only) {
                self.player.start_audio_only(url, at)
            } else {
                self.player.start(url, at)
            };
            match started {
                Ok(()) => return true,
                Err(e) => {
                    let kind = lumina_video_core::decode_attempts::classify(&e);
                    attempts.fail(kind, &e, &mut self.decode_memory);
                }
            }
        }
    }

    fn next_decoder(&mut self, raw: &str, stalled_for: Option<Duration>) -> bool {
        let (Some(url), Some(s)) = (self.url.clone(), self.session.as_ref()) else {
            return false;
        };
        if self.has_played {
            return false;
        }
        let at = s.position as u32;
        let Some(attempts) = self.attempts.as_mut() else {
            return false;
        };
        match stalled_for {
            Some(waited) => attempts.stalled(waited, &mut self.decode_memory),
            None => attempts.fail(
                lumina_video_core::decode_attempts::classify(raw),
                raw,
                &mut self.decode_memory,
            ),
        }
        self.buffering_since = None;
        self.zap.note_restart();
        let moved = self.start_next_candidate(&url, at);
        self.trace_attempts();
        moved
    }

    fn begin_planned(&mut self, url: &str, at: u32) -> Result<(), String> {
        self.plan_attempts();
        if self.attempts.is_none() || self.session.as_ref().is_some_and(|s| s.audio_only) {
            self.attempts = None;
            return self.begin(url, at);
        }
        if self.start_next_candidate(url, at) {
            Ok(())
        } else {
            self.attempts = None;
            let _ = self.player.pin_decoder(None);
            self.begin(url, at)
        }
    }

    fn note_playing(&mut self) {
        let Some(attempts) = self.attempts.as_mut() else {
            return;
        };
        let first = attempts.winner().is_none();
        attempts.playing();
        if !first {
            return;
        }
        if attempts.software_won_after_hardware() {
            self.software_note = Some(format!(
                "Hardware decoding failed, so this video plays in software and may stutter. {}",
                attempts.hardware_reasons().join("; ")
            ));
        }
        self.trace_attempts();
    }

    fn begin(&mut self, url: &str, at: u32) -> Result<(), String> {
        if self.session.as_ref().is_some_and(|s| s.audio_only) {
            self.player.start_audio_only(url, at)
        } else {
            self.player.start(url, at)
        }
    }

    fn resolved(&mut self, data: &Data, item: MediaItem, stream: Stream, info: Option<StreamInfo>) {
        let start = stream.resume_secs;
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let from_info = info.as_ref().and_then(crate::stream_need::from_stream);
        if info.is_some() {
            s.stream_info = info;
        }
        self.zap.note_resolved(Instant::now());
        s.title = item.title.clone();
        s.synopsis = item.overview.clone();
        s.season = item.season_number;
        s.episode = item.episode_number;
        s.episode_title =
            (item.kind == tv_core::media::MediaKind::Episode).then(|| item.title.clone());
        s.live = stream.live;
        s.audio_only = stream.audio_only;
        s.container = stream.container.clone();
        s.duration = if s.live {
            0.0
        } else {
            item.runtime_secs.unwrap_or(0) as f64
        };
        s.position = start as f64;
        s.last_report = start as f64;
        let id = s.id.clone();
        self.url = Some(stream.url.clone());
        self.player.set_colour(stream.colour);
        self.need_hint =
            from_info.or_else(|| crate::stream_need::from_item(&item, stream.colour.as_ref()));
        match self.begin_planned(&stream.url, start) {
            Ok(()) => {
                log::info!(
                    "playback started: {}{}{}, resume at {start} s",
                    if stream.live { "live" } else { "on demand" },
                    if stream.audio_only {
                        ", audio only"
                    } else {
                        ""
                    },
                    stream
                        .container
                        .as_deref()
                        .map(|c| format!(", {c}"))
                        .unwrap_or_default()
                );
                log::debug!("playback title {:?}", item.title);
                self.started = true;
                if !stream.live {
                    data.session_event(&id, SessionPhase::Started, start as f64, false);
                }
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn choose_quality(&mut self, data: &Data, option: &str) -> bool {
        let Some(s) = self.session.as_ref() else {
            return false;
        };
        let known = s
            .quality
            .as_ref()
            .is_some_and(|q| q.options.iter().any(|o| o.id == option));
        if !known || self.switch.is_some() {
            return false;
        }
        let resume_at = s.position as u32;
        self.switch = Some(Switch {
            job: data.stream_with_job(s.id.clone(), option.to_string(), resume_at),
            option: option.to_string(),
            resume_at,
        });
        true
    }

    pub fn retry(&mut self, data: &Data) -> bool {
        let stalled = self
            .session
            .as_ref()
            .is_some_and(|s| s.flow == Flow::Stalled);
        if !stalled {
            return false;
        }
        self.restart_here(data)
    }

    fn restart_here(&mut self, data: &Data) -> bool {
        let (Some(url), Some(s)) = (self.url.clone(), self.session.as_mut()) else {
            return false;
        };
        self.retries += 1;
        let at = s.position as u32;
        s.flow = Flow::Recovering(self.retries);
        self.buffering_since = None;
        let id = s.id.clone();
        match self.begin(&url, at) {
            Ok(()) => {
                self.first_frame = false;
                data.session_event(&id, SessionPhase::Progress, at as f64, false);
                true
            }
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }

    pub fn skip_target(&self) -> Option<Segment> {
        let s = self.session.as_ref()?;
        segment_at(&s.segments, SegmentKind::Intro, s.position)
            .or_else(|| segment_at(&s.segments, SegmentKind::Recap, s.position))
            .or_else(|| {
                s.next
                    .is_none()
                    .then(|| segment_at(&s.segments, SegmentKind::Credits, s.position))
                    .flatten()
            })
    }

    pub fn skip(&mut self, _data: &Data) -> bool {
        let Some(seg) = self.skip_target() else {
            return false;
        };
        self.player.seek_to(seg.end_secs);
        if let Some(s) = self.session.as_mut() {
            s.position = seg.end_secs;
        }
        true
    }

    pub fn cancel_next(&mut self) {
        self.countdown_cancelled = true;
        if let Some(s) = self.session.as_mut() {
            s.countdown = None;
        }
    }

    pub fn play_next(&mut self, data: &Data) -> bool {
        let Some(next) = self.session.as_ref().and_then(|s| s.next.clone()) else {
            return false;
        };
        self.play(data, &next.id);
        true
    }

    pub fn tick(&mut self, data: &Data) -> bool {
        self.tick_at(data, Instant::now())
    }

    fn apply_extras(&mut self, extras: Extras) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        s.quality = extras.quality;
        if let Some(q) = &s.quality
            && s.stream_info
                .as_ref()
                .is_none_or(|i| i.method != tv_core::playback::PlayMethod::Transcode)
        {
            s.stream_info = Some(q.current.clone());
        }
        s.external_subs = external_subs(extras.tracks.as_ref());
        s.segments = extras.segments;
        if s.chapters.is_empty() {
            s.chapters = extras
                .chapters
                .iter()
                .map(|c| lumina_video_core::player_api::ChapterMark {
                    start_secs: c.start_secs as f64,
                    title: Some(c.title.clone()),
                })
                .collect();
        }
        s.trickplay = extras.trickplay;
        s.next = extras.next;
    }

    fn poll_switch(&mut self, data: &Data) {
        let Some(sw) = self.switch.as_mut() else {
            return;
        };
        match sw.job.poll() {
            Some(Ok((stream, info))) => {
                let (option, resume_at) = (sw.option.clone(), sw.resume_at);
                self.switch = None;
                if let Some(s) = self.session.as_mut() {
                    s.stream_info = Some(info.clone());
                } else {
                    return;
                }
                self.url = Some(stream.url.clone());
                self.need_hint = crate::stream_need::from_stream(&info);
                self.player.set_colour(info.colour);
                let started = self.begin_planned(&stream.url, resume_at);
                let Some(s) = self.session.as_mut() else {
                    return;
                };
                match started {
                    Ok(()) => {
                        self.first_frame = false;
                        s.position = resume_at as f64;
                        s.flow = Flow::Switching;
                        if let Some(q) = s.quality.as_mut() {
                            q.selected = option;
                            q.current = info;
                        }
                        let id = s.id.clone();
                        data.session_event(&id, SessionPhase::Progress, resume_at as f64, false);
                    }
                    Err(e) => self.fail(e),
                }
            }
            Some(Err(e)) => self.refuse_switch(&e),
            None if !sw.job.is_pending() => self.refuse_switch("the source did not answer"),
            None => {}
        }
    }

    pub fn tick_at(&mut self, data: &Data, now: Instant) -> bool {
        if let Some(job) = &mut self.pending {
            match job.poll() {
                Some(Ok((item, stream, info))) => {
                    self.pending = None;
                    self.resolved(data, item, stream, info);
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
        if let Some(job) = &mut self.extras {
            match job.poll() {
                Some(extras) => {
                    self.extras = None;
                    self.apply_extras(extras);
                }
                None if !job.is_pending() => self.extras = None,
                None => {}
            }
        }
        self.poll_switch(data);
        self.poll_report();
        if !self.started {
            return false;
        }
        let dt = self
            .last_tick
            .map(|t| now.saturating_duration_since(t))
            .unwrap_or(Duration::ZERO);
        self.last_tick = Some(now);
        let polled = std::time::Instant::now();
        let events = self.player.poll();
        self.last_poll_ms = polled.elapsed().as_secs_f32() * 1000.0;
        let mut ended = None;
        let mut failed = None;
        let mut played = false;
        {
            let Some(s) = self.session.as_mut() else {
                return false;
            };
            for e in events {
                if !matches!(e, PlayerEvent::Position(_)) {
                    crate::wake::notify();
                }
                match e {
                    PlayerEvent::Position(p) => {
                        s.position = p;
                        if s.phase == Phase::Starting {
                            s.phase = Phase::Playing;
                        }
                        if matches!(
                            s.flow,
                            Flow::Switching | Flow::Recovering(_) | Flow::Stalled
                        ) {
                            s.flow = Flow::Smooth;
                        }
                        if !self.first_frame {
                            if let Some(opened) = self.player.opened_at() {
                                self.zap.note_opened(opened);
                            }
                            if let Some(marks) = self.player.stream_marks() {
                                self.zap.note_marks(marks);
                            }
                            self.zap.note_first_frame(Instant::now());
                            log::info!("{}", self.zap.log_line());
                            crate::wake::notify();
                        }
                        self.first_frame = true;
                        self.has_played = true;
                        if s.flow == Flow::Smooth {
                            self.retries = 0;
                        }
                        played = true;
                    }
                    PlayerEvent::Duration(d) if !s.live => s.duration = d,
                    PlayerEvent::Duration(_) => {}
                    PlayerEvent::Paused(p) => {
                        s.phase = if p { Phase::Paused } else { Phase::Playing }
                    }
                    PlayerEvent::Tracks(t) => {
                        log::debug!(
                            "tracks: {} audio, {} subtitles",
                            t.iter().filter(|x| x.kind == "audio").count(),
                            t.iter().filter(|x| x.kind == "sub").count()
                        );
                        s.audio = t.iter().filter(|x| x.kind == "audio").cloned().collect();
                        s.subs = t.iter().filter(|x| x.kind == "sub").cloned().collect();
                        if !self.audio_settled
                            && let Some(id) = description_swap(&s.audio)
                        {
                            self.audio_settled = true;
                            self.player.set_audio(id);
                            for a in s.audio.iter_mut() {
                                a.selected = a.id == id;
                            }
                        } else if !s.audio.is_empty() && s.audio.iter().any(|a| a.selected) {
                            self.audio_settled = true;
                        }
                    }
                    PlayerEvent::Chapters(c) => {
                        if !c.is_empty() || s.chapters.is_empty() {
                            s.chapters = c;
                        }
                    }
                    PlayerEvent::Variants(v, selected) => {
                        s.variants = v;
                        s.selected_variant = selected;
                    }
                    PlayerEvent::Buffering(p) => {
                        s.buffering = p;
                        if p >= 100 {
                            self.buffering_since = None;
                            if matches!(s.flow, Flow::Buffering(_) | Flow::Stalled) {
                                s.flow = Flow::Smooth;
                            }
                        } else if !matches!(s.flow, Flow::Switching | Flow::Recovering(_)) {
                            if self.buffering_since.is_none() {
                                self.buffering_since = Some(now);
                            }
                            if s.flow != Flow::Stalled {
                                s.flow = Flow::Buffering(p);
                            }
                        }
                    }
                    PlayerEvent::Ended { finished } => ended = Some(finished),
                    PlayerEvent::Exited => {
                        if ended.is_none() {
                            ended = Some(false)
                        }
                    }
                    PlayerEvent::Failed(e) => failed = Some(e),
                }
            }
            if let (Some(since), Flow::Buffering(_)) = (self.buffering_since, s.flow)
                && now.saturating_duration_since(since).as_secs_f64() >= self.stall_after_secs
            {
                log::warn!(
                    "playback stalled: buffering for {:.1} s at {:.0} s",
                    self.stall_after_secs,
                    s.position
                );
                s.flow = Flow::Stalled;
            }
            if ended.is_none()
                && failed.is_none()
                && !s.live
                && (s.position - s.last_report).abs() >= self.report_every_secs
            {
                s.last_report = s.position;
                let (id, pos, paused) = (s.id.clone(), s.position, s.phase == Phase::Paused);
                data.session_event(&id, SessionPhase::Progress, pos, paused);
                data.report(&id, pos as u32, false);
            }
            let in_credits = s.next.is_some()
                && (segment_at(&s.segments, SegmentKind::Credits, s.position).is_some()
                    || (s.duration > 0.0 && s.duration - s.position <= self.countdown_secs * 1.5));
            if !in_credits || self.countdown_cancelled {
                s.countdown = None;
            } else if self.autoplay {
                let left = match s.countdown {
                    None => self.countdown_secs,
                    Some(l) if s.phase == Phase::Paused => l,
                    Some(l) => l - dt.as_secs_f64(),
                };
                s.countdown = Some(left.max(0.0));
                if left <= 0.0
                    && let Some(n) = &s.next
                {
                    self.autoplay_ready = Some(n.id.clone());
                }
            }
        }
        if played {
            self.note_playing();
        }
        if self.attempts.is_some() && !self.has_played && failed.is_none() {
            let started = *self.attempt_started.get_or_insert(now);
            let waited = now.saturating_duration_since(started);
            let hardware_now = self
                .attempts
                .as_ref()
                .and_then(|a| a.current())
                .is_some_and(|c| c.hardware);
            let more = self.attempts.as_ref().is_some_and(|a| a.has_more());
            if hardware_now
                && more
                && waited.as_secs_f64() >= self.stall_after_secs
                && self.next_decoder("", Some(waited))
            {
                return false;
            }
        }
        if let Some(e) = failed {
            if self.next_decoder(&e, None) {
                return false;
            }
            let retryable =
                self.has_played && self.retries < self.max_retries && self.url.is_some();
            if retryable && self.restart_here(data) {
                return false;
            }
            self.fail(e);
            return false;
        }
        if let Some(reached_end) = ended {
            let s = self.session.take().unwrap();
            self.started = false;
            if !s.live {
                data.session_event(&s.id, SessionPhase::Stopped, s.position, false);
                let finished = session_finished(&s, reached_end);
                data.report(&s.id, s.position as u32, finished);
            }
            return true;
        }
        false
    }

    pub fn player_colour(&self) -> Option<tv_core::colour::ColourInfo> {
        self.player.colour()
    }

    pub fn stop(&mut self, data: &Data) {
        self.pending = None;
        self.extras = None;
        self.switch = None;
        let started = std::mem::replace(&mut self.started, false);
        if let Some(s) = self.session.take() {
            log::info!(
                "playback stop at {:.0} s{}",
                s.position,
                if s.live { ", live" } else { "" }
            );
            self.player.stop();
            if started && !s.live {
                data.session_event(&s.id, SessionPhase::Stopped, s.position, false);
            }
            if started && !s.live {
                let finished = session_finished(&s, false);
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

    #[test]
    fn the_autoplay_line_takes_an_optional_resume_offset() {
        assert_eq!(
            autoplay_target("url http://h:8096/a.mkv"),
            Some(("http://h:8096/a.mkv", 0))
        );
        assert_eq!(
            autoplay_target("url http://h:8096/a.mkv?x=1 start=4162"),
            Some(("http://h:8096/a.mkv?x=1", 4162))
        );
        assert_eq!(autoplay_target("url http://h/a start=soon"), None);
        assert_eq!(autoplay_target("BBC One"), None);
    }

    #[test]
    fn the_autoplay_preference_line_names_every_output_preference_by_its_label() {
        use lumina_video_core::audio_policy::OutputPreference;
        for p in OutputPreference::ALL {
            assert_eq!(autoplay_preference(&format!("pref {}", p.label())), Some(p));
        }
        assert_eq!(autoplay_audio_track("audio 2"), Some(2));
        assert_eq!(autoplay_audio_track("audio loud"), None);
        assert_eq!(autoplay_audio_track("BBC Radio"), None);
        assert_eq!(autoplay_preference("pref loud"), None);
        assert_eq!(autoplay_preference("url http://h/a"), None);
    }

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

    fn wait_extras(pb: &mut Playback, d: &Data) {
        let t = Instant::now();
        while pb.extras_pending() && t.elapsed() < Duration::from_secs(5) {
            pb.tick(d);
            std::thread::sleep(Duration::from_millis(2));
        }
        pb.tick(d);
    }

    fn wait_switch(pb: &mut Playback, d: &Data) {
        let t = Instant::now();
        while pb.is_switching() && t.elapsed() < Duration::from_secs(5) {
            pb.tick(d);
            std::thread::sleep(Duration::from_millis(2));
        }
        pb.tick(d);
    }

    fn started(pb: &Playback) -> Vec<(String, u32)> {
        pb.fake.as_ref().unwrap().lock().unwrap().started.clone()
    }

    fn playing_with(set: impl Fn(&mut crate::player::FakePlayer)) -> (Playback, Data) {
        let d = data();
        let mut pb = Playback::with_fake();
        set(&mut pb.fake.as_ref().unwrap().lock().unwrap());
        pb.play(&d, &MediaId::new("demo", "movie-1"));
        until_started(&mut pb, &d);
        wait_extras(&mut pb, &d);
        (pb, d)
    }

    fn playing(id: &str) -> (Playback, Data) {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", id));
        until_started(&mut pb, &d);
        wait_extras(&mut pb, &d);
        (pb, d)
    }

    #[test]
    fn quality_options_and_current_stream_info_load_after_start() {
        let (pb, _d) = playing("movie-1");
        let q = pb.session.as_ref().unwrap().quality.as_ref().unwrap();
        let ids: Vec<_> = q.options.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, ["direct", "1080", "480"]);
        assert_eq!(q.selected, "direct");
        assert_eq!(q.current.height, Some(1080));
    }

    #[test]
    fn choosing_a_quality_restarts_the_stream_at_the_same_position() {
        let (mut pb, d) = playing("movie-1");
        pb.push_event(PlayerEvent::Position(1000.0));
        pb.tick(&d);
        assert!(pb.choose_quality(&d, "480"));
        assert!(pb.is_switching());
        wait_switch(&mut pb, &d);
        let starts = started(&pb);
        assert_eq!(starts.len(), 2);
        assert!(starts[1].0.ends_with("q=480"), "{}", starts[1].0);
        assert_eq!(starts[1].1, 1000);
        let s = pb.session.as_ref().unwrap();
        assert_eq!(s.position, 1000.0);
        let q = s.quality.as_ref().unwrap();
        assert_eq!(q.selected, "480");
        assert_eq!(q.current.height, Some(480));
        assert_eq!(s.flow, Flow::Switching);
        pb.push_event(PlayerEvent::Position(1001.0));
        pb.tick(&d);
        assert_eq!(pb.session.as_ref().unwrap().flow, Flow::Smooth);
    }

    #[test]
    fn choosing_an_unknown_quality_changes_nothing() {
        let (mut pb, d) = playing("movie-1");
        assert!(!pb.choose_quality(&d, "bogus"));
        assert!(!pb.is_switching());
        assert_eq!(started(&pb).len(), 1);
    }

    fn offer(pb: &mut Playback, id: &str, label: &str) {
        let q = pb.session.as_mut().unwrap().quality.as_mut().unwrap();
        let mut o = q.options[0].clone();
        o.id = id.into();
        o.label = label.into();
        q.options.push(o);
    }

    #[test]
    fn a_quality_the_source_refuses_says_why_and_keeps_playing() {
        let (mut pb, d) = playing("movie-1");
        offer(&mut pb, "bogus", "1080p 20 Mbps");
        assert!(pb.choose_quality(&d, "bogus"));
        wait_switch(&mut pb, &d);
        let note = pb.take_notice().unwrap_or_default();
        assert!(
            note.contains("1080p 20 Mbps") && note.contains("unknown option bogus"),
            "{note}"
        );
        assert_eq!(started(&pb).len(), 1);
        assert!(pb.take_failure().is_none());
        assert!(pb.take_notice().is_none());
    }

    #[test]
    fn a_transcode_the_server_fails_says_so_and_never_goes_back_to_the_original() {
        let (mut pb, d) = playing("movie-1");
        let option = "transcode:h264:1280x720";
        offer(&mut pb, option, "720p 8 Mbps");
        assert!(pb.choose_quality(&d, option));
        wait_switch(&mut pb, &d);
        let mut shown = None;
        for _ in 0..20 {
            pb.push_event(PlayerEvent::Failed("Server returned 5XX".into()));
            pb.tick(&d);
            shown = pb.take_failure();
            if shown.is_some() {
                break;
            }
        }
        let shown = shown.unwrap_or_default();
        assert!(
            shown.contains("server could not transcode") && shown.contains("5XX"),
            "{shown}"
        );
        assert!(
            started(&pb)[1..]
                .iter()
                .all(|(url, _)| url.contains(option))
        );
    }

    #[test]
    fn a_failure_never_shows_a_url_with_credentials() {
        let (mut pb, d) = playing("movie-1");
        pb.push_event(PlayerEvent::Failed(
            "could not open http://bob:pw1@iptv.example/get.php?username=bob&password=pw1".into(),
        ));
        pb.tick(&d);
        let shown = pb.take_failure().unwrap_or_default();
        assert!(!shown.contains("pw1") && !shown.contains("bob"), "{shown}");
        assert!(shown.contains("http://iptv.example"), "{shown}");
    }

    #[test]
    fn a_network_drop_resumes_at_the_same_position() {
        let (mut pb, d) = playing("movie-1");
        pb.push_event(PlayerEvent::Position(500.0));
        pb.push_event(PlayerEvent::Failed("network error".into()));
        pb.tick(&d);
        let starts = started(&pb);
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[1].0, starts[0].0);
        assert_eq!(starts[1].1, 500);
        let s = pb.session.as_ref().unwrap();
        assert_eq!(s.flow, Flow::Recovering(1));
        assert!(pb.take_failure().is_none());
        pb.push_event(PlayerEvent::Position(503.0));
        pb.tick(&d);
        assert_eq!(pb.session.as_ref().unwrap().flow, Flow::Smooth);
    }

    #[test]
    fn repeated_drops_without_progress_give_up() {
        let (mut pb, d) = playing("movie-1");
        pb.push_event(PlayerEvent::Position(500.0));
        pb.tick(&d);
        for _ in 0..pb.max_retries {
            pb.push_event(PlayerEvent::Failed("network error".into()));
            pb.tick(&d);
            assert!(pb.take_failure().is_none());
        }
        pb.push_event(PlayerEvent::Failed("network error".into()));
        pb.tick(&d);
        assert_eq!(pb.take_failure().as_deref(), Some("network error"));
    }

    #[test]
    fn progress_between_drops_resets_the_retry_budget() {
        let (mut pb, d) = playing("movie-1");
        pb.push_event(PlayerEvent::Position(500.0));
        pb.tick(&d);
        for round in 0..(pb.max_retries * 2) {
            pb.push_event(PlayerEvent::Failed("network error".into()));
            pb.tick(&d);
            pb.push_event(PlayerEvent::Position(510.0 + round as f64 * 10.0));
            pb.tick(&d);
            assert!(pb.take_failure().is_none(), "round {round}");
        }
    }

    fn fake_options(
        gpu0_free_gb: f64,
        gpu1_free_gb: f64,
    ) -> lumina_video_core::decode_attempts::DecodeOptions {
        use lumina_video_core::decode_attempts::*;
        let gpu = |n: u32| DecodeDevice {
            key: format!("cuda:{n}"),
            label: format!("GPU {n}"),
        };
        let report = |n: u32, gb: f64| DeviceReport {
            key: format!("cuda:{n}"),
            free_bytes: Some((gb * 1024.0 * 1024.0 * 1024.0) as u64),
            total_bytes: None,
        };
        DecodeOptions {
            candidates: vec![
                DecodeCandidate::hardware("nvh264dec", Some(gpu(0)), 257),
                DecodeCandidate::hardware("nvh264dec", Some(gpu(1)), 257)
                    .with_factory("nvh264device1dec"),
                DecodeCandidate::software("avdec_h264", 256),
            ],
            devices: vec![report(0, gpu0_free_gb), report(1, gpu1_free_gb)],
        }
    }

    fn behave(
        f: &mut crate::player::FakePlayer,
        factory: &str,
        gpu: &str,
        b: crate::player::FakeBehaviour,
    ) {
        f.behaviours.push((factory.into(), Some(gpu.into()), b));
    }

    fn attempt_lines(pb: &Playback) -> Vec<String> {
        pb.decoder_attempts()
            .unwrap()
            .rows
            .iter()
            .map(|r| r.value.clone())
            .collect()
    }

    #[test]
    fn a_failed_first_gpu_falls_through_to_the_next_gpu_then_plays_in_hardware() {
        use crate::player::FakeBehaviour::*;
        let (mut pb, d) = playing_with(|f| {
            f.options = fake_options(1.8, 90.0);
            behave(f, "nvh264device1dec", "cuda:1", FailNegotiation);
        });
        pb.tick(&d);
        assert!(pb.take_failure().is_none());
        assert_eq!(started(&pb).len(), 2);
        let pins = pb.fake.as_ref().unwrap().lock().unwrap().pins.clone();
        assert_eq!(
            &pins[pins.len() - 2..],
            [
                Some("nvh264dec on GPU 1".to_string()),
                Some("nvh264dec on GPU 0".to_string())
            ]
        );
        pb.push_event(PlayerEvent::Position(1.0));
        pb.tick(&d);
        let lines = attempt_lines(&pb);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines[0].contains("could not accept this stream"),
            "{lines:?}"
        );
        assert_eq!(lines[1], "nvh264dec: playing");
        assert!(pb.software_note().is_none());
        assert_eq!(
            pb.decoder_attempts().unwrap().winner.as_deref(),
            Some("nvh264dec on GPU 0")
        );
    }

    #[test]
    fn every_failure_kind_moves_on_and_all_failing_ends_in_software_with_every_reason() {
        use crate::player::FakeBehaviour::*;
        let (mut pb, d) = playing_with(|f| {
            f.options = fake_options(1.8, 90.0);
            behave(f, "nvh264device1dec", "cuda:1", FailNegotiation);
            behave(
                f,
                "nvh264dec",
                "cuda:0",
                FailInit("CUDA_ERROR_OUT_OF_MEMORY".into()),
            );
        });
        pb.tick(&d);
        pb.tick(&d);
        assert!(pb.take_failure().is_none());
        assert_eq!(started(&pb).len(), 3);
        pb.push_event(PlayerEvent::Position(1.0));
        pb.tick(&d);
        let view = pb.decoder_attempts().unwrap();
        assert_eq!(view.winner.as_deref(), Some("avdec_h264, software"));
        let verdict = view.verdict.expect("software after hardware says why");
        assert!(
            verdict.starts_with("no hardware decoder could start: "),
            "{verdict}"
        );
        assert!(
            verdict.contains("GPU 0: out of memory, 1.8 GB free, needs about"),
            "{verdict}"
        );
        assert!(
            verdict.contains("GPU 1: could not accept this stream"),
            "{verdict}"
        );
        let note = pb.software_note().expect("the note shows once it plays");
        assert!(
            note.contains("software") && note.contains("GPU 0"),
            "{note}"
        );
    }

    #[test]
    fn a_decoder_that_gives_no_first_frame_in_the_stall_time_is_replaced() {
        use crate::player::FakeBehaviour::*;
        let (mut pb, d) = playing_with(|f| {
            f.options = fake_options(90.0, 1.0);
            behave(f, "nvh264dec", "cuda:0", Stall);
        });
        let t0 = Instant::now();
        pb.tick_at(&d, t0);
        assert_eq!(started(&pb).len(), 1);
        pb.tick_at(&d, t0 + Duration::from_secs_f64(pb.stall_after_secs + 1.0));
        assert_eq!(started(&pb).len(), 2);
        let lines = attempt_lines(&pb);
        assert!(lines[0].contains("no picture after"), "{lines:?}");
        let pins = pb.fake.as_ref().unwrap().lock().unwrap().pins.clone();
        assert_eq!(pins.last().unwrap().as_deref(), Some("nvh264dec on GPU 1"));
    }

    #[test]
    fn a_known_bad_candidate_is_skipped_on_the_next_play() {
        use crate::player::FakeBehaviour::*;
        let (mut pb, d) = playing_with(|f| {
            f.options = fake_options(90.0, 90.0);
            behave(f, "nvh264dec", "cuda:0", FailInit("boom".into()));
        });
        pb.tick(&d);
        let first_failed = Instant::now();
        while attempt_lines(&pb).len() < 2 && first_failed.elapsed() < Duration::from_secs(2) {
            pb.tick(&d);
            std::thread::sleep(Duration::from_millis(2));
        }
        pb.play(&d, &MediaId::new("demo", "movie-1"));
        until_started(&mut pb, &d);
        let lines = attempt_lines(&pb);
        assert!(lines[0].contains("skipped, failed earlier"), "{lines:?}");
        let fake = pb.fake.as_ref().unwrap().lock().unwrap();
        assert_eq!(
            fake.pinned.as_ref().unwrap().device.as_ref().unwrap().key,
            "cuda:1"
        );
    }

    #[test]
    fn a_new_play_puts_every_decoder_rank_back() {
        use crate::player::FakeBehaviour::*;
        let (mut pb, d) = playing_with(|f| {
            f.options = fake_options(90.0, 90.0);
            behave(f, "nvh264dec", "cuda:0", FailNegotiation);
        });
        pb.tick(&d);
        pb.play(&d, &MediaId::new("demo", "movie-2"));
        let fake = pb.fake.as_ref().unwrap().lock().unwrap();
        assert_eq!(fake.pinned, None);
        drop(fake);
        assert!(pb.software_note().is_none());
        assert!(pb.decoder_attempts().is_none());
    }

    #[test]
    fn a_software_failure_after_every_candidate_still_fails_visibly() {
        use crate::player::FakeBehaviour::*;
        let (mut pb, d) = playing_with(|f| {
            f.options = fake_options(90.0, 90.0);
            behave(f, "nvh264dec", "cuda:0", FailNegotiation);
            behave(f, "nvh264device1dec", "cuda:1", FailNegotiation);
        });
        pb.tick(&d);
        pb.tick(&d);
        pb.push_event(PlayerEvent::Failed("no such file".into()));
        pb.tick(&d);
        assert_eq!(pb.take_failure().as_deref(), Some("no such file"));
        assert_eq!(started(&pb).len(), 3);
    }

    #[test]
    fn a_failure_after_playing_does_not_touch_the_decoder_choice() {
        let (mut pb, d) = playing_with(|f| f.options = fake_options(90.0, 90.0));
        pb.push_event(PlayerEvent::Position(5.0));
        pb.tick(&d);
        let pins_before = pb.fake.as_ref().unwrap().lock().unwrap().pins.len();
        pb.push_event(PlayerEvent::Failed("network error".into()));
        pb.tick(&d);
        let pins_after = pb.fake.as_ref().unwrap().lock().unwrap().pins.len();
        assert_eq!(pins_before, pins_after);
        assert!(pb.software_note().is_none());
    }

    #[test]
    fn a_stream_with_no_candidates_plays_as_before_with_no_attempts_block() {
        let (pb, _d) = playing("movie-1");
        assert!(pb.decoder_attempts().is_none());
        assert_eq!(started(&pb).len(), 1);
    }

    #[test]
    fn a_failure_before_the_first_frame_is_not_retried() {
        let (mut pb, d) = playing("movie-2");
        pb.push_event(PlayerEvent::Failed("no such file".into()));
        pb.tick(&d);
        assert_eq!(pb.take_failure().as_deref(), Some("no such file"));
        assert_eq!(started(&pb).len(), 1);
    }

    #[test]
    fn slow_buffering_becomes_stalled_and_retry_restarts_at_the_position() {
        let (mut pb, d) = playing("movie-1");
        pb.push_event(PlayerEvent::Position(700.0));
        pb.tick(&d);
        let t0 = Instant::now();
        pb.push_event(PlayerEvent::Buffering(20));
        pb.tick_at(&d, t0);
        assert_eq!(pb.session.as_ref().unwrap().flow, Flow::Buffering(20));
        pb.tick_at(&d, t0 + Duration::from_secs_f64(pb.stall_after_secs - 1.0));
        assert_eq!(pb.session.as_ref().unwrap().flow, Flow::Buffering(20));
        pb.tick_at(&d, t0 + Duration::from_secs_f64(pb.stall_after_secs + 1.0));
        assert_eq!(pb.session.as_ref().unwrap().flow, Flow::Stalled);
        assert!(pb.retry(&d));
        let starts = started(&pb);
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[1].1, 700);
        assert_eq!(pb.session.as_ref().unwrap().flow, Flow::Recovering(1));
    }

    #[test]
    fn buffering_that_completes_never_stalls() {
        let (mut pb, d) = playing("movie-1");
        let t0 = Instant::now();
        pb.push_event(PlayerEvent::Buffering(30));
        pb.tick_at(&d, t0);
        pb.push_event(PlayerEvent::Buffering(100));
        pb.tick_at(&d, t0 + Duration::from_secs(2));
        pb.tick_at(&d, t0 + Duration::from_secs(60));
        assert_eq!(pb.session.as_ref().unwrap().flow, Flow::Smooth);
        assert!(!pb.retry(&d));
    }

    #[test]
    fn skip_intro_is_offered_only_inside_the_intro_and_seeks_to_its_end() {
        let (mut pb, d) = playing("movie-1");
        pb.push_event(PlayerEvent::Position(10.0));
        pb.tick(&d);
        assert!(pb.skip_target().is_none());
        pb.push_event(PlayerEvent::Position(40.0));
        pb.tick(&d);
        let seg = pb.skip_target().expect("intro is offered at 40 s");
        assert_eq!(seg.kind, tv_core::playback::SegmentKind::Intro);
        assert!(pb.skip(&d));
        let actions = pb.fake.as_ref().unwrap().lock().unwrap().actions.clone();
        assert_eq!(actions.last().unwrap(), "seek_to 90");
        pb.push_event(PlayerEvent::Position(91.0));
        pb.tick(&d);
        assert!(pb.skip_target().is_none());
        assert!(!pb.skip(&d));
    }

    #[test]
    fn skip_credits_is_offered_inside_the_credits_of_a_movie_and_seeks_to_their_end() {
        let (mut pb, d) = playing("movie-1");
        pb.session.as_mut().unwrap().segments = vec![tv_core::playback::Segment {
            kind: tv_core::playback::SegmentKind::Credits,
            start_secs: 500.0,
            end_secs: 600.0,
        }];
        pb.push_event(PlayerEvent::Position(100.0));
        pb.tick(&d);
        assert!(pb.skip_target().is_none());
        pb.push_event(PlayerEvent::Position(520.0));
        pb.tick(&d);
        let seg = pb.skip_target().expect("credits are offered at 520 s");
        assert_eq!(seg.kind, tv_core::playback::SegmentKind::Credits);
        assert_eq!(
            crate::overlay_view::skip_label(pb.session.as_ref().unwrap()).as_deref(),
            Some("Skip credits")
        );
        assert!(pb.skip(&d));
        let actions = pb.fake.as_ref().unwrap().lock().unwrap().actions.clone();
        assert_eq!(actions.last().unwrap(), "seek_to 600");
    }

    #[test]
    fn a_countdown_to_the_next_episode_starts_in_the_credits_and_autoplays() {
        let (mut pb, d) = playing("show-1-s1e1");
        let next = pb
            .session
            .as_ref()
            .unwrap()
            .next
            .clone()
            .expect("next episode");
        assert_eq!(next.id, MediaId::new("demo", "show-1-s1e2"));
        pb.push_event(PlayerEvent::Position(100.0));
        pb.tick(&d);
        assert!(pb.session.as_ref().unwrap().countdown.is_none());
        let t0 = Instant::now();
        pb.push_event(PlayerEvent::Position(2590.0));
        pb.tick_at(&d, t0);
        let left = pb.session.as_ref().unwrap().countdown.unwrap();
        assert!((left - pb.countdown_secs).abs() < 0.01, "{left}");
        pb.tick_at(&d, t0 + Duration::from_secs(4));
        let left = pb.session.as_ref().unwrap().countdown.unwrap();
        assert!((left - (pb.countdown_secs - 4.0)).abs() < 0.01, "{left}");
        assert!(pb.take_autoplay().is_none());
        pb.tick_at(&d, t0 + Duration::from_secs_f64(pb.countdown_secs + 1.0));
        assert_eq!(pb.take_autoplay(), Some(next.id));
        assert!(pb.take_autoplay().is_none());
    }

    #[test]
    fn the_countdown_freezes_while_paused_and_cancel_stops_autoplay() {
        let (mut pb, d) = playing("show-1-s1e1");
        let t0 = Instant::now();
        pb.push_event(PlayerEvent::Position(2590.0));
        pb.tick_at(&d, t0);
        pb.push_event(PlayerEvent::Paused(true));
        pb.tick_at(&d, t0 + Duration::from_secs(5));
        pb.tick_at(&d, t0 + Duration::from_secs(30));
        let left = pb.session.as_ref().unwrap().countdown.unwrap();
        assert!((left - pb.countdown_secs).abs() < 0.01, "{left}");
        pb.push_event(PlayerEvent::Paused(false));
        pb.tick_at(&d, t0 + Duration::from_secs(31));
        pb.cancel_next();
        assert!(pb.session.as_ref().unwrap().countdown.is_none());
        pb.tick_at(&d, t0 + Duration::from_secs(100));
        assert!(pb.take_autoplay().is_none());
        assert!(pb.session.as_ref().unwrap().countdown.is_none());
    }

    #[test]
    fn handing_over_to_the_next_episode_from_the_credits_marks_the_first_watched() {
        let (mut pb, d) = playing("show-1-s1e1");
        let t0 = Instant::now();
        let duration = pb.session.as_ref().unwrap().duration;
        pb.session.as_mut().unwrap().segments = vec![tv_core::playback::Segment {
            kind: tv_core::playback::SegmentKind::Credits,
            start_secs: duration * 0.4,
            end_secs: duration,
        }];
        pb.push_event(PlayerEvent::Position(duration * 0.5));
        pb.tick_at(&d, t0);
        assert!(pb.session.as_ref().unwrap().countdown.is_some());
        assert!(pb.play_next(&d));
        until_started(&mut pb, &d);
        let first = movie(&d, "show-1-s1e1");
        assert!(first.watched, "episode 1 stays unwatched after handover");
        assert_eq!(first.resume_secs, None);
    }

    #[test]
    fn backing_out_in_the_credits_marks_the_episode_watched() {
        let (mut pb, d) = playing("show-1-s1e1");
        let t0 = Instant::now();
        let duration = pb.session.as_ref().unwrap().duration;
        pb.session.as_mut().unwrap().segments = vec![tv_core::playback::Segment {
            kind: tv_core::playback::SegmentKind::Credits,
            start_secs: duration * 0.4,
            end_secs: duration,
        }];
        pb.push_event(PlayerEvent::Position(duration * 0.5));
        pb.tick_at(&d, t0);
        pb.stop(&d);
        assert!(movie(&d, "show-1-s1e1").watched);
    }

    #[test]
    fn with_autoplay_off_the_next_episode_waits_for_the_user() {
        let (mut pb, d) = playing("show-1-s1e1");
        pb.autoplay = false;
        let t0 = Instant::now();
        pb.push_event(PlayerEvent::Position(2590.0));
        pb.tick_at(&d, t0);
        pb.tick_at(&d, t0 + Duration::from_secs(60));
        assert!(pb.take_autoplay().is_none());
        assert!(pb.session.as_ref().unwrap().next.is_some());
        assert!(pb.play_next(&d));
        assert_eq!(
            pb.session.as_ref().unwrap().id,
            MediaId::new("demo", "show-1-s1e2")
        );
    }

    #[test]
    fn seeking_back_out_of_the_credits_clears_the_countdown() {
        let (mut pb, d) = playing("show-1-s1e1");
        let t0 = Instant::now();
        pb.push_event(PlayerEvent::Position(2590.0));
        pb.tick_at(&d, t0);
        assert!(pb.session.as_ref().unwrap().countdown.is_some());
        pb.push_event(PlayerEvent::Position(1200.0));
        pb.tick_at(&d, t0 + Duration::from_secs(1));
        assert!(pb.session.as_ref().unwrap().countdown.is_none());
    }

    #[test]
    fn a_movie_has_no_next_episode() {
        let (mut pb, d) = playing("movie-1");
        assert!(pb.session.as_ref().unwrap().next.is_none());
        pb.push_event(PlayerEvent::Position(550.0));
        pb.tick(&d);
        assert!(pb.session.as_ref().unwrap().countdown.is_none());
    }

    #[test]
    fn play_start_progress_and_stop_are_reported_to_the_session_api() {
        use std::sync::{Arc, Mutex};
        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut r = crate::data::base_registry();
        let shared = log.clone();
        r.register_type(
            tv_core::sources::built_in_spec("demo", "Demo"),
            Arc::new(move |c: &tv_core::registry::BuildContext<'_>| {
                Ok(Arc::new(
                    tv_core::demo::Demo::with_id(&c.entry.id).with_session_log(shared.clone()),
                ) as Arc<dyn tv_core::provider::Provider>)
            }),
        );
        let cfg = tv_core::registry::Config::parse(
            "[[provider]]\nid='demo'\ntype='demo'\nname='Demo library'\n",
        )
        .unwrap();
        r.build(&cfg, &tv_core::registry::MemoryCredentials::default());
        let d = Data::new(r);
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "movie-2"));
        until_started(&mut pb, &d);
        pb.push_event(PlayerEvent::Position(5.0));
        pb.tick(&d);
        pb.push_event(PlayerEvent::Position(16.0));
        pb.tick(&d);
        pb.stop(&d);
        d.reporter.flush();
        let log = log.lock().unwrap().clone();
        assert_eq!(
            log,
            [
                "started movie-2 0",
                "progressed movie-2 16",
                "stopped movie-2 16"
            ]
        );
    }

    #[test]
    fn chapters_variants_and_buffering_reach_the_session() {
        use lumina_video_core::player_api::{ChapterMark, QualityVariant};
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
    fn chapters_survive_a_stream_that_reports_none() {
        use lumina_video_core::player_api::ChapterMark;
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "movie-1"));
        until_started(&mut pb, &d);
        pb.push_event(PlayerEvent::Chapters(vec![ChapterMark {
            start_secs: 0.0,
            title: Some("Opening".into()),
        }]));
        pb.tick(&d);
        assert_eq!(pb.session.as_ref().unwrap().chapters.len(), 1);
        pb.push_event(PlayerEvent::Chapters(Vec::new()));
        pb.tick(&d);
        assert_eq!(
            pb.session.as_ref().unwrap().chapters.len(),
            1,
            "an HLS stream without chapters wiped the list"
        );
    }

    #[test]
    fn the_widened_player_controls_reach_the_backend() {
        use lumina_video_core::player_api::Aspect;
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
        pb.play(&d, &MediaId::new("demo", "movie-1"));
        assert!(pb.is_resolving());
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
    fn a_live_stream_starts_at_zero_with_no_duration_and_no_resume() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "channel-1"));
        until_started(&mut pb, &d);
        let s = pb.session.as_ref().unwrap();
        assert!(s.live);
        assert_eq!(s.duration, 0.0);
        assert_eq!(s.position, 0.0);
        let started = pb.fake.as_ref().unwrap().lock().unwrap().started.clone();
        assert_eq!(started[0].1, 0);
    }

    #[test]
    fn a_live_session_reports_no_progress_and_is_never_marked_finished() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.report_every_secs = 5.0;
        pb.play(&d, &MediaId::new("demo", "channel-1"));
        until_started(&mut pb, &d);
        pb.push_event(PlayerEvent::Position(120.0));
        pb.tick(&d);
        pb.push_event(PlayerEvent::Position(130.0));
        pb.tick(&d);
        assert_eq!(resume_of(&d, "channel-1"), None);
        pb.push_event(PlayerEvent::Ended { finished: false });
        assert!(pb.tick(&d));
        assert_eq!(resume_of(&d, "channel-1"), None);
        assert!(!movie(&d, "channel-1").watched);
    }

    #[test]
    fn a_live_session_ignores_the_duration_the_player_reports() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "channel-1"));
        until_started(&mut pb, &d);
        pb.push_event(PlayerEvent::Duration(3600.0));
        pb.push_event(PlayerEvent::Position(10.0));
        pb.tick(&d);
        assert_eq!(pb.session.as_ref().unwrap().duration, 0.0);
    }

    #[test]
    fn stopping_a_live_session_reports_nothing() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "channel-1"));
        until_started(&mut pb, &d);
        pb.push_event(PlayerEvent::Position(60.0));
        pb.tick(&d);
        pb.stop(&d);
        assert!(!pb.is_active());
        assert_eq!(resume_of(&d, "channel-1"), None);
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
    fn the_player_chose_the_audio_description_track_so_the_main_track_is_selected_instead() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "channel-1"));
        until_started(&mut pb, &d);
        let mut nar = Track::new(0, "audio");
        nar.lang = Some("NAR".into());
        nar.description = true;
        nar.selected = true;
        nar.codec = Some("MPEG-1 Audio".into());
        let mut eng = Track::new(1, "audio");
        eng.lang = Some("eng".into());
        eng.codec = Some("AC-3".into());
        pb.push_event(PlayerEvent::Tracks(vec![nar, eng]));
        pb.tick(&d);
        let s = pb.session.as_ref().unwrap();
        assert_eq!(s.audio.iter().find(|t| t.selected).map(|t| t.id), Some(1));
        let actions = pb.fake.as_ref().unwrap().lock().unwrap().actions.clone();
        assert!(actions.contains(&"audio 1".to_string()), "{actions:?}");
    }

    #[test]
    fn a_main_track_already_chosen_is_left_alone_and_a_later_choice_by_the_user_is_kept() {
        let d = data();
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", "channel-1"));
        until_started(&mut pb, &d);
        let mut eng = Track::new(0, "audio");
        eng.lang = Some("eng".into());
        eng.selected = true;
        let mut nar = Track::new(1, "audio");
        nar.lang = Some("NAR".into());
        nar.description = true;
        pb.push_event(PlayerEvent::Tracks(vec![eng.clone(), nar.clone()]));
        pb.tick(&d);
        eng.selected = false;
        nar.selected = true;
        pb.push_event(PlayerEvent::Tracks(vec![eng, nar]));
        pb.tick(&d);
        let actions = pb.fake.as_ref().unwrap().lock().unwrap().actions.clone();
        assert!(
            !actions.iter().any(|a| a.starts_with("audio ")),
            "{actions:?}"
        );
    }

    #[test]
    fn only_a_description_track_present_is_left_selected() {
        let mut nar = Track::new(0, "audio");
        nar.description = true;
        nar.selected = true;
        assert_eq!(description_swap(&[nar]), None);
    }

    #[test]
    fn the_audio_menu_labels_the_description_track() {
        let mut nar = Track::new(0, "audio");
        nar.lang = Some("NAR".into());
        nar.description = true;
        nar.codec = Some("MPEG-1 Audio".into());
        nar.channels = Some(2);
        let (label, detail) = crate::controls::track_label(&nar);
        assert_eq!(label, "Audio description");
        assert_eq!(detail, "MPEG-1 Audio, Stereo");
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
