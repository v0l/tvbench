use glass_bench_core::focus::Key;
use tv_core::playback::{PlayMethod, QualityOption};

use crate::overlay::{Action, Chip, Context, Focus, Menu, Overlay};
use crate::overlay_view::{Fade, MenuItem, Subtitle};
use crate::playback::{Phase, Playback, Session};
use lumina_video_core::player_api::{Aspect, Track};

pub const SPEEDS: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub hide_after: f32,
    pub subtitles: crate::subtitle_prefs::SubtitlePrefs,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            hide_after: 4.0,
            subtitles: crate::subtitle_prefs::SubtitlePrefs::default(),
        }
    }
}

pub struct Controls {
    pub overlay: Overlay,
    pub fade: Fade,
    pub prefs: Prefs,
    pub volume: u32,
    pub muted: bool,
    pub speed: f32,
    pub aspect: Aspect,
    pub subtitle_track: Option<i64>,
    pub external_subtitle: Option<tv_core_subtitles::Cues>,
    pub external_job: Option<crate::jobs::Job<Option<tv_core_subtitles::Cues>>>,
    pub info: Option<crate::playback_info::PlaybackInfo>,
    pub info_age: f32,
    pub hdr_view: crate::playback_info::HdrView,
    pub outlook_reason: Option<String>,
    pub info_scroll: [crate::list_scroll::ListScroll; 2],
    pub menu_scroll: crate::list_scroll::ListScroll,
    pub programme_ready: bool,
    bitstream_refusal_logged: Option<String>,
    pub tap: Option<(f32, f32, f32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HdrEnv {
    pub display: Option<tv_core::hdr::DisplayHdr>,
    pub link: Option<tv_core::hdr::HdrLink>,
    pub kind: tv_core::hdr::DisplayKind,
    pub peak_nits: Option<f32>,
    pub display_name: Option<String>,
    pub link_text: Option<String>,
    pub surface: Option<lumina_video_core::playback_plan::SurfaceOffer>,
    pub gpu: Option<lumina_video_core::playback_plan::GpuCaps>,
    pub output_ramp: Option<String>,
}

impl HdrEnv {
    pub fn decide(
        &self,
        setting_auto: bool,
        colour: Option<&tv_core::colour::ColourInfo>,
    ) -> tv_core::hdr::HdrDecision {
        let d = tv_core::hdr::decide_hdr_output(
            setting_auto,
            self.display,
            colour,
            self.link.unwrap_or(tv_core::hdr::HdrLink::Rgb10),
        );
        tv_core::hdr::limit_to_surface(d, self.surface.as_ref(), self.gpu.as_ref())
    }

    pub fn surface_reason(&self) -> Option<String> {
        tv_core::hdr::surface_block(self.surface.as_ref(), self.gpu.as_ref())
    }

    pub fn noun(&self) -> &'static str {
        self.kind.noun()
    }

    pub fn display_text(&self) -> String {
        match self.display {
            None => "not read on this platform".into(),
            Some(d) if !d.pq && !d.hlg && !d.static_metadata_type1 => match &self.display_name {
                Some(n) => format!("SDR display ({n}, no HDR block)"),
                None => "SDR display (no HDR block)".into(),
            },
            Some(d) if !(d.pq && d.static_metadata_type1) => "did not report HDR10".into(),
            Some(_) => match self.peak_nits {
                Some(n) => format!("reports HDR10, up to {n:.0} nits"),
                None => "reports HDR10".into(),
            },
        }
    }

    pub fn setting_hint(&self) -> String {
        let noun = self.noun();
        match self.display {
            None => {
                format!("The {noun} was not read on this platform, HDR video is tone mapped to SDR")
            }
            Some(d) if d.pq && d.static_metadata_type1 => {
                let head = format!("The {noun} {}", self.display_text());
                if self.surface_reason().is_some() {
                    format!(
                        "{head}, but this window cannot ask for HDR, so HDR video is tone mapped to SDR"
                    )
                } else {
                    format!("{head}. Auto sends HDR when the video is HDR")
                }
            }
            Some(_) => format!("The {noun} did not report HDR10, HDR video is tone mapped to SDR"),
        }
    }
}

pub const INFO_REFRESH_SECS: f32 = 1.0;
const PICTURE_SUBTITLE_REASON: &str = "Picture subtitles cannot be fetched as text";

pub fn fetch_cues(url: &str) -> Option<tv_core_subtitles::Cues> {
    let mut res = ureq::get(url).call().ok()?;
    let text = res.body_mut().read_to_string().ok()?;
    let track = lumina_video_core::subtitles::SubtitleTrack::from_srt(&text).ok()?;
    Some(tv_core_subtitles::Cues(
        track
            .cues
            .into_iter()
            .map(|c| (c.start.as_secs_f64(), c.end.as_secs_f64(), c.text))
            .collect(),
    ))
}

pub mod tv_core_subtitles {
    #[derive(Clone, Debug, Default)]
    pub struct Cues(pub Vec<(f64, f64, String)>);

    impl Cues {
        pub fn at(&self, t: f64) -> Option<&str> {
            self.0
                .iter()
                .find(|(s, e, _)| t >= *s && t < *e)
                .map(|(_, _, x)| x.as_str())
        }
    }
}

pub fn aspect_name(a: Aspect) -> &'static str {
    match a {
        Aspect::Fit => "Fit",
        Aspect::Fill => "Fill",
        Aspect::Stretch => "Stretch",
    }
}

pub fn chips_for(s: &Session) -> Vec<Chip> {
    let mut out = if s.live {
        vec![Chip::PlayPause]
    } else {
        vec![
            Chip::Previous,
            Chip::Back10,
            Chip::PlayPause,
            Chip::Forward30,
            Chip::Next,
        ]
    };
    out.push(Chip::Volume);
    if s.audio.len() > 1 {
        out.push(Chip::Audio);
    }
    out.push(Chip::Subtitles);
    if s.quality.as_ref().is_some_and(|q| q.options.len() > 1) {
        out.push(Chip::Quality);
    }
    if !s.live {
        out.push(Chip::Speed);
    }
    out.push(Chip::Aspect);
    out.push(Chip::Info);
    out
}

pub fn info_tabs(s: &Session, programme_ready: bool) -> Vec<Menu> {
    let mut tabs = Vec::new();
    if s.live {
        if programme_ready {
            tabs.push(Menu::Programme);
        }
        tabs.push(Menu::Stats);
    } else {
        tabs.push(Menu::Stats);
        if !s.chapters.is_empty() {
            tabs.push(Menu::Chapters);
        }
    }
    tabs
}

pub fn track_label(t: &Track) -> (String, String) {
    let lang = t
        .lang
        .clone()
        .or_else(|| t.title.clone())
        .unwrap_or_else(|| format!("Track {}", t.id + 1));
    let mut detail: Vec<String> = Vec::new();
    if let Some(c) = &t.codec {
        let atmos = lumina_video_core::player_api::atmos_core_suffix(c, t.title.as_deref());
        match atmos {
            _ if t.atmos => detail.push(format!("{c} Atmos")),
            Some(s) => detail.push(format!("{c} ({s})")),
            None => detail.push(c.clone()),
        }
    }
    if let Some(ch) = t.channels {
        detail.push(match ch {
            1 => "Mono".to_string(),
            2 => "Stereo".to_string(),
            6 => "5.1".to_string(),
            8 => "7.1".to_string(),
            n => format!("{n} ch"),
        });
    }
    if t.default {
        detail.push("Default".into());
    }
    if t.forced {
        detail.push("Forced".into());
    }
    if t.sdh {
        detail.push("SDH".into());
    }
    let label = if t.description {
        "Audio description".to_string()
    } else {
        match (&t.title, &t.lang) {
            (Some(title), Some(lang)) if title != lang => format!("{lang}, {title}"),
            _ => lang,
        }
    };
    (label, detail.join(", "))
}

pub fn quality_label(o: &QualityOption) -> (String, String) {
    let detail = match (o.height, o.max_bitrate) {
        (Some(h), Some(b)) => format!("{h}p, {} Mbps", b / 1_000_000),
        (Some(h), None) => format!("{h}p"),
        _ => String::new(),
    };
    (o.label.clone(), detail)
}

impl Controls {
    pub fn new(prefs: Prefs) -> Controls {
        Controls {
            overlay: Overlay::new(prefs.hide_after),
            fade: Fade::new(),
            prefs,
            volume: 100,
            muted: false,
            speed: 1.0,
            aspect: Aspect::Fit,
            subtitle_track: None,
            external_subtitle: None,
            external_job: None,
            info: None,
            info_age: 0.0,
            hdr_view: crate::playback_info::HdrView::default(),
            outlook_reason: None,
            info_scroll: Default::default(),
            menu_scroll: Default::default(),
            programme_ready: false,
            bitstream_refusal_logged: None,
            tap: None,
        }
    }

    pub fn follow_focus(&self) {
        self.info_scroll.iter().for_each(|s| s.follow_focus());
        self.menu_scroll.follow_focus();
    }

    pub fn hold_scroll(&self) {
        self.info_scroll.iter().for_each(|s| s.hold());
        self.menu_scroll.hold();
    }

    pub fn log_bitstream_refusal(&mut self, refusal: Option<&str>) {
        let line = crate::playback_info::refusal_line(refusal);
        if line == self.bitstream_refusal_logged {
            return;
        }
        if let Some(line) = &line {
            log::info!("{line}");
        }
        self.bitstream_refusal_logged = line;
    }

    pub fn refresh_info(
        &mut self,
        pb: &Playback,
        setting_auto: bool,
        hdr_env: &HdrEnv,
        link_text: Option<String>,
    ) {
        let Some(s) = pb.session.as_ref() else {
            self.info = None;
            return;
        };
        let reading = pb.player.reading();
        let declared = s.stream_info.as_ref().and_then(|i| i.colour);
        let from_player = pb.player_colour();
        let colour = from_player.or(declared);
        let drops_colour = from_player.is_none()
            && reading.presented.is_none()
            && declared.is_some_and(|c| c.range.is_hdr());
        let decision = if drops_colour && setting_auto {
            tv_core::hdr::HdrDecision::Sdr(tv_core::hdr::SdrReason::DecoderDropsColour)
        } else {
            hdr_env.decide(setting_auto, colour.as_ref())
        };
        self.hdr_view = crate::playback_info::HdrView {
            setting_auto,
            decision: Some(decision),
            link: link_text,
            kind: hdr_env.kind,
            display: Some(hdr_env.display_text()),
            surface_reason: hdr_env.surface_reason(),
            output_ramp: hdr_env.output_ramp.clone(),
        };
        let audio = s.audio.iter().find(|t| t.selected);
        let inputs = crate::playback_info::Inputs {
            stream: s.stream_info.as_ref(),
            report: pb.play_report.as_ref(),
            colour,
            reading: &reading,
            audio,
            audio_pick: crate::playback_info::audio_pick_reason(&s.audio),
            subtitle: crate::playback_info::subtitle_view(
                &s.subs,
                &s.external_subs,
                self.subtitle_track,
            ),
            hdr: self.hdr_view.clone(),
            source_url: pb.source_url(),
            signal: pb.signal,
            zap_ms: pb.zap.total_ms(),
            zap_stages: pb.zap.rows(),
            live: s.live,
            audio_only: s.audio_only,
            outlook: self.outlook_reason.clone(),
            decoder_note: pb.software_note().map(str::to_string).or_else(|| {
                (!lumina_video_core::capabilities::opened_gpu()
                    .is_none_or(|g| g.texture_format_16bit_norm)
                    && (declared.is_some_and(|c| c.range.is_hdr())
                        || s.stream_info
                            .as_ref()
                            .is_some_and(|i| i.bit_depth.unwrap_or(8) > 8)))
                .then(|| {
                    "10 bit planes held as 16 bit floats: this GPU has no 16 bit textures"
                        .to_string()
                })
            }),
            attempts: pb.decoder_attempts(),
            container: s.container.clone(),
            bitstream_refusal: pb.player.bitstream_refusal(),
        };
        self.info = Some(crate::playback_info::PlaybackInfo::build(&inputs));
        if let Some(hdr) = self
            .info
            .as_ref()
            .and_then(|i| i.sections().find(|s| s.title == "HDR"))
        {
            let rows: Vec<String> = hdr
                .rows
                .iter()
                .map(|r| format!("{}: {}", r.label, r.value))
                .collect();
            log::debug!("info panel HDR: {}", rows.join("; "));
        }
        self.info_age = 0.0;
    }

    pub fn info_rows(&self) -> usize {
        self.info
            .as_ref()
            .map(|i| crate::info_panel::flat_rows(i).len())
            .unwrap_or(0)
    }

    pub fn reset(&mut self) {
        let prefs = self.prefs.clone();
        *self = Controls::new(prefs);
    }

    pub fn context(&self, pb: &Playback) -> Context {
        let s = pb.session.as_ref();
        let chips = s.map(chips_for).unwrap_or_default();
        Context {
            duration: s.map(|s| s.duration).unwrap_or(0.0),
            position: s.map(|s| s.position).unwrap_or(0.0),
            menu_len: match self.overlay.focus {
                Focus::Menu(Menu::Stats, _) => self.info_rows(),
                Focus::Menu(m, _) => s.map(|s| self.menu_items(m, s).len()).unwrap_or(0),
                _ => 0,
            },
            skip_offered: pb.skip_target().is_some(),
            card_offered: s.is_some_and(|s| s.countdown.is_some()),
            paused: s.is_some_and(|s| s.phase == Phase::Paused),
            has_next: s.is_some_and(|s| s.next.is_some()),
            has_prev: false,
            info_tabs: s
                .map(|s| info_tabs(s, self.programme_ready))
                .unwrap_or_default(),
            chips,
        }
    }

    pub fn menu_items(&self, m: Menu, s: &Session) -> Vec<MenuItem> {
        match m {
            Menu::Audio => s
                .audio
                .iter()
                .map(|t| {
                    let (label, detail) = track_label(t);
                    MenuItem {
                        label,
                        detail,
                        selected: t.selected,
                        disabled: t.unavailable.clone(),
                    }
                })
                .collect(),
            Menu::Subtitles => {
                let mut v = vec![MenuItem {
                    label: "Off".into(),
                    detail: String::new(),
                    selected: self.subtitle_track.is_none(),
                    disabled: None,
                }];
                for t in &s.subs {
                    let (label, detail) = track_label(t);
                    v.push(MenuItem {
                        label,
                        detail,
                        selected: self.subtitle_track == Some(t.id),
                        disabled: None,
                    });
                }
                for e in s.offered_subs() {
                    let mut t = Track::new(e.id, "sub");
                    t.lang = e.lang.clone();
                    t.title = e.title.clone();
                    let (label, detail) = track_label(&t);
                    v.push(MenuItem {
                        label,
                        detail: if e.embedded {
                            detail
                        } else if detail.is_empty() {
                            "External".into()
                        } else {
                            format!("{detail}, External")
                        },
                        selected: self.subtitle_track == Some(e.id),
                        disabled: e
                            .url
                            .is_none()
                            .then(|| PICTURE_SUBTITLE_REASON.to_string()),
                    });
                }
                v
            }
            Menu::Quality => s
                .quality
                .as_ref()
                .map(|q| {
                    q.options
                        .iter()
                        .map(|o| {
                            let (label, detail) = quality_label(o);
                            MenuItem {
                                label,
                                detail,
                                selected: q.selected == o.id,
                                disabled: None,
                            }
                        })
                        .collect()
                })
                .unwrap_or_default(),
            Menu::Speed => SPEEDS
                .iter()
                .map(|x| MenuItem {
                    label: crate::overlay_view::speed_text(*x),
                    detail: if (*x - 1.0).abs() < 0.001 {
                        "Normal".into()
                    } else {
                        String::new()
                    },
                    selected: (self.speed - x).abs() < 0.001,
                    disabled: None,
                })
                .collect(),
            Menu::Aspect => [Aspect::Fit, Aspect::Fill, Aspect::Stretch]
                .iter()
                .map(|a| MenuItem {
                    label: aspect_name(*a).into(),
                    detail: match a {
                        Aspect::Fit => "Whole picture, bars if needed".into(),
                        Aspect::Fill => "Fills the screen, crops edges".into(),
                        Aspect::Stretch => "Fills the screen, distorts".into(),
                    },
                    selected: self.aspect == *a,
                    disabled: None,
                })
                .collect(),
            Menu::Chapters => s
                .chapters
                .iter()
                .map(|c| MenuItem {
                    label: c
                        .title
                        .clone()
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| {
                            format!("Chapter at {}", crate::overlay_view::clock(c.start_secs))
                        }),
                    detail: crate::overlay_view::clock(c.start_secs),
                    selected: false,
                    disabled: None,
                })
                .collect(),
            Menu::Info | Menu::Stats | Menu::Programme => Vec::new(),
        }
    }

    pub fn key(&mut self, key: Key, pb: &mut Playback, data: &crate::data::Data) -> bool {
        self.drive(Some(key), pb, data)
    }

    pub fn back(&mut self, pb: &mut Playback, data: &crate::data::Data) -> bool {
        self.drive(None, pb, data)
    }

    fn drive(&mut self, key: Option<Key>, pb: &mut Playback, data: &crate::data::Data) -> bool {
        self.follow_focus();
        let cx = self.context(pb);
        let focus_before = self.overlay.focus.clone();
        let action = match key {
            Some(k) => self.overlay.press(k, &cx),
            None => self.overlay.back(&cx),
        };
        let chapter_starts: Vec<f64> = pb
            .session
            .as_ref()
            .map(|s| s.chapters.iter().map(|c| c.start_secs).collect())
            .unwrap_or_default();
        let position = pb.session.as_ref().map(|s| s.position).unwrap_or(0.0);
        match action {
            Action::None => {}
            Action::TogglePause => pb.player.toggle_pause(),
            Action::SeekBy(d) => pb.player.seek(d),
            Action::SeekTo(t) => pb.player.seek_to(t),
            Action::Previous => pb.player.seek_to(0.0),
            Action::NextEpisode => {
                pb.play_next(data);
            }
            Action::VolumeStep(d) => {
                self.volume = (self.volume as i32 + d).clamp(0, 100) as u32;
                pb.player.set_volume(self.volume);
            }
            Action::ToggleMute => {
                self.muted = !self.muted;
                pb.player.set_muted(self.muted);
            }
            Action::OpenMenu(Menu::Info) => {
                let first = self.key_info_tab(pb);
                self.overlay.focus = Focus::Menu(first, 0);
                if first == Menu::Stats {
                    self.info_age = f32::MAX;
                }
            }
            Action::OpenMenu(m) => {
                let start = self.selected_index(m, pb);
                self.overlay.focus = Focus::Menu(m, start);
            }
            Action::Pick(m, i) => self.pick(m, i, pb, data),
            Action::Skip => {
                pb.skip(data);
            }
            Action::CancelNext => pb.cancel_next(),
            Action::ChapterJump(d) => {
                if let Some(t) = crate::overlay::jump_chapter(&chapter_starts, position, d) {
                    pb.player.seek_to(t);
                }
            }
            Action::Stop => return true,
        }
        if cx.skip_offered && self.overlay.skip_focused && focus_before == Focus::Hidden {
            self.overlay.focus = Focus::Hidden;
        }
        if pb
            .session
            .as_ref()
            .is_some_and(|s| s.flow == crate::playback::Flow::Stalled)
            && key == Some(Key::Select)
        {
            pb.retry(data);
        }
        false
    }

    fn selected_index(&self, m: Menu, pb: &Playback) -> usize {
        let Some(s) = pb.session.as_ref() else {
            return 0;
        };
        self.menu_items(m, s)
            .iter()
            .position(|i| i.selected)
            .unwrap_or(0)
    }

    fn pick(&mut self, m: Menu, i: usize, pb: &mut Playback, data: &crate::data::Data) {
        let Some(s) = pb.session.as_ref() else {
            return;
        };
        match m {
            Menu::Audio => {
                if let Some(t) = s.audio.get(i) {
                    if t.unavailable.is_some() {
                        return;
                    }
                    let id = t.id;
                    pb.player.set_audio(id);
                }
            }
            Menu::Subtitles => {
                if i == 0 {
                    self.subtitle_track = None;
                    self.external_subtitle = None;
                    self.external_job = None;
                    pb.player.set_subtitle(None);
                } else if let Some(t) = s.subs.get(i - 1) {
                    let id = t.id;
                    self.subtitle_track = Some(id);
                    self.external_subtitle = None;
                    self.external_job = None;
                    pb.player.set_subtitle(Some(id));
                } else if let Some(e) = s.offered_subs().nth(i - 1 - s.subs.len()) {
                    let (id, Some(url)) = (e.id, e.url.clone()) else {
                        return;
                    };
                    self.subtitle_track = Some(id);
                    self.external_subtitle = None;
                    pb.player.set_subtitle(None);
                    self.external_job = Some(crate::jobs::Job::spawn(
                        std::time::Duration::from_secs(10),
                        move |_| fetch_cues(&url),
                    ));
                }
            }
            Menu::Quality => {
                let id = s
                    .quality
                    .as_ref()
                    .and_then(|q| q.options.get(i))
                    .map(|o| o.id.clone());
                if let Some(id) = id {
                    pb.choose_quality(data, &id);
                }
            }
            Menu::Speed => {
                if let Some(x) = SPEEDS.get(i) {
                    self.speed = *x;
                    pb.player.set_speed(*x);
                }
            }
            Menu::Aspect => {
                let a = [Aspect::Fit, Aspect::Fill, Aspect::Stretch][i.min(2)];
                self.aspect = a;
                pb.player.set_aspect(a);
            }
            Menu::Chapters => {
                if let Some(c) = s.chapters.get(i) {
                    let t = c.start_secs;
                    pb.player.seek_to(t);
                }
            }
            Menu::Info | Menu::Stats | Menu::Programme => {}
        }
    }

    fn info_chip(pb: &Playback) -> usize {
        pb.session
            .as_ref()
            .map(chips_for)
            .and_then(|l| l.iter().position(|x| *x == Chip::Info))
            .unwrap_or(0)
    }

    fn info_open(&self) -> bool {
        self.overlay.focus.menu().is_some_and(Menu::is_info_tab)
    }

    pub fn key_info_tab(&self, pb: &Playback) -> Menu {
        let live = pb.session.as_ref().is_some_and(|s| s.live);
        if live && self.programme_ready {
            Menu::Programme
        } else {
            Menu::Stats
        }
    }

    pub fn open_info_tab(&mut self, pb: &Playback, tab: Menu) {
        if pb.session.is_none() {
            return;
        }
        let tab = if pb
            .session
            .as_ref()
            .is_some_and(|s| info_tabs(s, self.programme_ready).contains(&tab))
        {
            tab
        } else {
            self.key_info_tab(pb)
        };
        self.follow_focus();
        self.overlay.idle = 0.0;
        self.overlay.focus = Focus::Menu(tab, 0);
        if tab == Menu::Stats {
            self.info_age = f32::MAX;
            log::debug!("playback info panel opened");
        }
    }

    pub fn toggle_info(&mut self, pb: &Playback) {
        if pb.session.is_none() {
            return;
        }
        if self.info_open() {
            self.overlay.focus = Focus::Bar(Self::info_chip(pb));
            return;
        }
        let first = self.key_info_tab(pb);
        self.open_info_tab(pb, first);
    }

    pub fn open_stats(&mut self, pb: &Playback) {
        self.open_info_tab(pb, Menu::Stats);
    }

    pub fn step(&mut self, dt: f32, paused: bool, reduced: bool) {
        if let Some(job) = &mut self.external_job
            && let Some(done) = job.poll()
        {
            self.external_subtitle = done;
            self.external_job = None;
        }
        self.overlay.hide_after = self.prefs.hide_after;
        self.overlay.step(dt, paused);
        self.fade.follow(self.overlay.visible(), reduced);
        self.fade.step(dt);
        self.info_scroll.iter().for_each(|s| s.step(dt));
        self.menu_scroll.step(dt);
    }

    pub fn subtitle_for(&self, pb: &Playback) -> Option<Subtitle> {
        let s = pb.session.as_ref()?;
        self.subtitle_track?;
        let sp = &self.prefs.subtitles;
        let t = (s.position - sp.delay_secs()).max(0.0);
        let text = pb.player.embedded_subtitle(t).or_else(|| {
            self.external_subtitle
                .as_ref()
                .and_then(|c| c.at(t))
                .map(str::to_string)
        })?;
        Some(Subtitle {
            text,
            size: sp.size(),
            lines_from_bottom: sp.lines_from_bottom(),
            background: sp.plate,
            opacity: sp.opacity(),
        })
    }
}

pub fn method_label(m: PlayMethod) -> &'static str {
    match m {
        PlayMethod::DirectPlay => "Direct play",
        PlayMethod::DirectStream => "Direct stream",
        PlayMethod::Transcode => "Transcoding",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Data, default_registry};
    use lumina_video_core::player_api::PlayerEvent;
    use tv_core::media::MediaId;

    fn playing(id: &str) -> (Playback, Data, Controls) {
        let d = Data::new(default_registry());
        let mut pb = Playback::with_fake();
        pb.play(&d, &MediaId::new("demo", id));
        let t = std::time::Instant::now();
        while (pb.is_resolving() || pb.extras_pending()) && t.elapsed().as_secs() < 5 {
            pb.tick(&d);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        pb.tick(&d);
        (pb, d, Controls::new(Prefs::default()))
    }

    fn actions(pb: &Playback) -> Vec<String> {
        pb.fake.as_ref().unwrap().lock().unwrap().actions.clone()
    }

    fn tracks(pb: &Playback) {
        use lumina_video_core::player_api::Track;
        let mut a1 = Track::new(0, "audio");
        a1.lang = Some("English".into());
        a1.selected = true;
        let mut a2 = Track::new(1, "audio");
        a2.lang = Some("Japanese".into());
        let mut s1 = Track::new(0, "sub");
        s1.lang = Some("English".into());
        s1.forced = true;
        pb.push_event(PlayerEvent::Tracks(vec![a1, a2, s1]));
    }

    #[test]
    fn the_bar_offers_the_audio_chip_only_with_two_tracks() {
        let (mut pb, d, _) = playing("movie-1");
        assert!(!chips_for(pb.session.as_ref().unwrap()).contains(&Chip::Audio));
        tracks(&pb);
        pb.tick(&d);
        let chips = chips_for(pb.session.as_ref().unwrap());
        assert!(chips.contains(&Chip::Audio));
        assert!(chips.contains(&Chip::Quality));
    }

    #[test]
    fn choosing_an_audio_track_from_the_menu_reaches_the_player() {
        let (mut pb, d, mut c) = playing("movie-1");
        tracks(&pb);
        pb.tick(&d);
        c.key(Key::Up, &mut pb, &d);
        let audio = chips_for(pb.session.as_ref().unwrap())
            .iter()
            .position(|x| *x == Chip::Audio)
            .unwrap();
        c.overlay.focus = Focus::Bar(audio);
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(c.overlay.focus, Focus::Menu(Menu::Audio, 0));
        c.key(Key::Down, &mut pb, &d);
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(actions(&pb).last().unwrap(), "audio 1");
    }

    #[test]
    fn subtitles_off_and_a_track_are_both_pickable() {
        let (mut pb, d, mut c) = playing("movie-1");
        tracks(&pb);
        pb.tick(&d);
        c.overlay.focus = Focus::Menu(Menu::Subtitles, 1);
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(c.subtitle_track, Some(0));
        assert_eq!(actions(&pb).last().unwrap(), "sub Some(0)");
        c.overlay.focus = Focus::Menu(Menu::Subtitles, 0);
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(c.subtitle_track, None);
        assert_eq!(actions(&pb).last().unwrap(), "sub None");
    }

    #[test]
    fn the_quality_menu_lists_provider_options_and_picking_restarts_in_place() {
        let (mut pb, d, mut c) = playing("movie-1");
        pb.push_event(PlayerEvent::Position(300.0));
        pb.tick(&d);
        let items = c.menu_items(Menu::Quality, pb.session.as_ref().unwrap());
        let labels: Vec<_> = items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Direct play", "1080p 8 Mbps", "480p 1.5 Mbps"]);
        assert!(items[0].selected);
        c.overlay.focus = Focus::Menu(Menu::Quality, 2);
        c.key(Key::Select, &mut pb, &d);
        let t = std::time::Instant::now();
        while pb.is_switching() && t.elapsed().as_secs() < 5 {
            pb.tick(&d);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let starts = pb.fake.as_ref().unwrap().lock().unwrap().started.clone();
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[1].1, 300);
    }

    #[test]
    fn speed_and_picture_menus_drive_the_player() {
        let (mut pb, d, mut c) = playing("movie-1");
        c.overlay.focus = Focus::Menu(Menu::Speed, 4);
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(actions(&pb).last().unwrap(), "speed 1.5");
        assert_eq!(c.speed, 1.5);
        c.overlay.focus = Focus::Menu(Menu::Aspect, 1);
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(actions(&pb).last().unwrap(), "aspect Fill");
    }

    #[test]
    fn opening_a_menu_starts_on_the_current_choice() {
        let (mut pb, d, mut c) = playing("movie-1");
        c.speed = 1.25;
        c.overlay.focus = Focus::Bar(
            chips_for(pb.session.as_ref().unwrap())
                .iter()
                .position(|x| *x == Chip::Speed)
                .unwrap(),
        );
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(c.overlay.focus, Focus::Menu(Menu::Speed, 3));
    }

    #[test]
    fn the_info_chip_opens_playback_info_and_chapters_are_the_next_tab() {
        let (mut pb, d, mut c) = playing("movie-1");
        pb.push_event(PlayerEvent::Chapters(vec![
            lumina_video_core::player_api::ChapterMark {
                start_secs: 0.0,
                title: Some("One".into()),
            },
            lumina_video_core::player_api::ChapterMark {
                start_secs: 100.0,
                title: None,
            },
        ]));
        pb.tick(&d);
        let info = chips_for(pb.session.as_ref().unwrap())
            .iter()
            .position(|x| *x == Chip::Info)
            .unwrap();
        c.overlay.focus = Focus::Bar(info);
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(c.overlay.focus, Focus::Menu(Menu::Stats, 0));
        assert_eq!(
            info_tabs(pb.session.as_ref().unwrap(), false),
            vec![Menu::Stats, Menu::Chapters]
        );
        c.overlay.focus = Focus::Menu(Menu::Chapters, 0);
        let items = c.menu_items(Menu::Chapters, pb.session.as_ref().unwrap());
        assert_eq!(items[1].label, "Chapter at 1:40");
        c.key(Key::Down, &mut pb, &d);
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(actions(&pb).last().unwrap(), "seek_to 100");
    }

    fn info_chips(c: &Controls, pb: &Playback) -> usize {
        let cx = c.context(pb);
        cx.chips
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                let mut o = Overlay::new(4.0);
                o.focus = Focus::Bar(*i);
                matches!(
                    o.press(Key::Select, &cx),
                    Action::OpenMenu(Menu::Info | Menu::Stats | Menu::Programme | Menu::Chapters)
                )
            })
            .count()
    }

    #[test]
    fn the_bar_has_exactly_one_info_chip_for_live_movie_and_radio() {
        let (pb, _d, c) = playing("movie-1");
        assert_eq!(info_chips(&c, &pb), 1, "movie");
        let (pb, _d, c) = playing("channel-1");
        assert!(pb.session.as_ref().unwrap().live);
        assert_eq!(info_chips(&c, &pb), 1, "live");
        let (mut pb, _d, c) = playing("channel-1");
        pb.session.as_mut().unwrap().audio_only = true;
        assert_eq!(info_chips(&c, &pb), 1, "radio");
    }

    #[test]
    fn the_seek_bar_commits_one_seek_on_select() {
        let (mut pb, d, mut c) = playing("movie-1");
        pb.push_event(PlayerEvent::Position(600.0));
        pb.tick(&d);
        c.key(Key::Right, &mut pb, &d);
        c.key(Key::Right, &mut pb, &d);
        assert!(actions(&pb).is_empty());
        c.key(Key::Select, &mut pb, &d);
        assert_eq!(actions(&pb).last().unwrap(), "seek_to 620");
    }

    #[test]
    fn a_live_stream_has_no_seek_chips_and_arrows_and_select_never_seek() {
        let (mut pb, d, mut c) = playing("channel-1");
        assert!(pb.session.as_ref().unwrap().live);
        let chips = chips_for(pb.session.as_ref().unwrap());
        for gone in [
            crate::overlay::Chip::Previous,
            crate::overlay::Chip::Back10,
            crate::overlay::Chip::Forward30,
            crate::overlay::Chip::Next,
            crate::overlay::Chip::Speed,
        ] {
            assert!(
                !chips.contains(&gone),
                "{gone:?} should not be offered live"
            );
        }
        assert!(chips.contains(&crate::overlay::Chip::PlayPause));
        pb.push_event(PlayerEvent::Position(600.0));
        pb.tick(&d);
        c.key(Key::Right, &mut pb, &d);
        c.key(Key::Right, &mut pb, &d);
        c.key(Key::Select, &mut pb, &d);
        assert!(
            !actions(&pb).iter().any(|a| a.contains("seek")),
            "{:?}",
            actions(&pb)
        );
    }

    #[test]
    fn back_with_everything_closed_asks_to_stop() {
        let (mut pb, d, mut c) = playing("movie-1");
        assert!(c.back(&mut pb, &d));
        c.key(Key::Up, &mut pb, &d);
        assert!(!c.back(&mut pb, &d));
        assert!(c.back(&mut pb, &d));
    }

    #[test]
    fn select_on_a_stalled_stream_retries_from_the_same_place() {
        let (mut pb, d, mut c) = playing("movie-1");
        pb.push_event(PlayerEvent::Position(400.0));
        pb.tick(&d);
        let t0 = std::time::Instant::now();
        pb.push_event(PlayerEvent::Buffering(10));
        pb.tick_at(&d, t0);
        pb.tick_at(&d, t0 + std::time::Duration::from_secs(30));
        assert_eq!(
            pb.session.as_ref().unwrap().flow,
            crate::playback::Flow::Stalled
        );
        c.key(Key::Select, &mut pb, &d);
        let starts = pb.fake.as_ref().unwrap().lock().unwrap().started.clone();
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[1].1, 400);
    }

    #[test]
    fn track_labels_carry_language_codec_channels_and_flags() {
        let mut t = Track::new(2, "audio");
        t.lang = Some("Japanese".into());
        t.codec = Some("EAC3".into());
        t.channels = Some(6);
        t.default = true;
        assert_eq!(
            track_label(&t),
            ("Japanese".to_string(), "EAC3, 5.1, Default".to_string())
        );
        let mut s = Track::new(0, "sub");
        s.lang = Some("English".into());
        s.title = Some("Commentary".into());
        s.forced = true;
        s.sdh = true;
        assert_eq!(
            track_label(&s),
            ("English, Commentary".to_string(), "Forced, SDH".to_string())
        );
        assert_eq!(track_label(&Track::new(4, "audio")).0, "Track 5");
    }

    #[test]
    fn external_subtitles_join_the_menu_and_load_cues() {
        let (mut pb, d, mut c) = playing("movie-1");
        let dir = std::env::temp_dir().join(format!("tvb-ext-sub-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("fr.srt");
        std::fs::write(&file, "1\n00:00:01,000 --> 00:00:03,000\nBonjour\n").unwrap();
        let cues = fetch_cues(&format!("file://{}", file.display()));
        assert!(cues.is_none());
        let parsed = lumina_video_core::subtitles::SubtitleTrack::from_srt(
            "1\n00:00:01,000 --> 00:00:03,000\nBonjour\n",
        )
        .unwrap();
        assert_eq!(parsed.cues.len(), 1);
        let s = pb.session.as_mut().unwrap();
        let before = c.menu_items(Menu::Subtitles, s).len();
        s.external_subs.push(crate::playback::ExternalSub {
            id: crate::playback::EXTERNAL_SUB_BASE,
            lang: Some("fra".into()),
            title: None,
            url: Some("http://127.0.0.1:1/x.srt".into()),
            embedded: false,
        });
        let items = c.menu_items(Menu::Subtitles, s);
        assert_eq!(items.len(), before + 1);
        assert_eq!(items.last().unwrap().label, "fra");
        assert!(items.last().unwrap().detail.contains("External"));
        c.pick(Menu::Subtitles, before, &mut pb, &d);
        assert_eq!(c.subtitle_track, Some(crate::playback::EXTERNAL_SUB_BASE));
        assert!(c.external_job.is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn each_subtitle_is_listed_once_whether_or_not_the_stream_carries_it() {
        let info = |id: &str, language: &str, external: bool, text_based: bool| {
            tv_core::playback::SubtitleTrackInfo {
                id: id.into(),
                language: Some(language.into()),
                title: None,
                codec: None,
                default: false,
                forced: false,
                sdh: false,
                external,
                text_based,
                url: text_based.then(|| format!("http://127.0.0.1:1/{id}.srt")),
            }
        };
        let list = tv_core::playback::TrackList {
            audio: Vec::new(),
            subtitles: vec![
                info("2", "eng", false, true),
                info("3", "ger", false, false),
                info("4", "fra", true, true),
            ],
        };
        let mut carried = Track::new(2, "sub");
        carried.lang = Some("eng".into());
        for (played_as, subs) in [
            ("direct play", vec![carried]),
            ("remux or transcode", Vec::new()),
        ] {
            let (mut pb, d, mut c) = playing("movie-1");
            pb.push_event(PlayerEvent::Tracks(subs));
            pb.tick(&d);
            let s = pb.session.as_mut().unwrap();
            s.external_subs = crate::playback::external_subs(Some(&list));
            let items = c.menu_items(Menu::Subtitles, s);
            let rows: Vec<_> = items
                .iter()
                .map(|m| (m.label.as_str(), m.disabled.as_deref()))
                .collect();
            let ger = ("ger", Some(PICTURE_SUBTITLE_REASON));
            let at = |label: &str| items.iter().position(|m| m.label == label).unwrap();
            assert_eq!(rows.len(), 4, "{played_as}: {rows:?}");
            for row in [("Off", None), ("eng", None), ("fra", None), ger] {
                assert!(rows.contains(&row), "{played_as}: {rows:?}");
            }
            c.pick(Menu::Subtitles, at("fra"), &mut pb, &d);
            let fra = Some(crate::playback::EXTERNAL_SUB_BASE + 2);
            assert_eq!(c.subtitle_track, fra, "{played_as}");
            c.pick(Menu::Subtitles, at("ger"), &mut pb, &d);
            assert_eq!(c.subtitle_track, fra, "{played_as}");
        }
    }

    #[test]
    fn subtitle_text_follows_the_position_and_the_delay() {
        let (mut pb, d, mut c) = playing("movie-1");
        c.subtitle_track = Some(0);
        c.external_subtitle = Some(tv_core_subtitles::Cues(vec![(10.0, 14.0, "Hello".into())]));
        pb.push_event(PlayerEvent::Position(11.0));
        pb.tick(&d);
        assert_eq!(c.subtitle_for(&pb).unwrap().text, "Hello");
        c.prefs.subtitles.delay_tenths = 25;
        assert!(c.subtitle_for(&pb).is_none());
        pb.push_event(PlayerEvent::Position(15.0));
        pb.tick(&d);
        assert_eq!(c.subtitle_for(&pb).unwrap().text, "Hello");
        pb.push_event(PlayerEvent::Position(17.0));
        pb.tick(&d);
        assert!(c.subtitle_for(&pb).is_none());
        c.subtitle_track = None;
        pb.push_event(PlayerEvent::Position(11.0));
        pb.tick(&d);
        assert!(c.subtitle_for(&pb).is_none());
    }

    #[test]
    fn the_default_bar_hides_after_four_idle_seconds_on_the_fake_clock() {
        let (pb, _d, mut c) = playing("movie-1");
        let cx = c.context(&pb);
        c.overlay.show(&cx);
        assert!(c.overlay.visible());
        c.overlay.step(3.9, false);
        assert!(c.overlay.visible());
        c.overlay.step(0.2, false);
        assert!(!c.overlay.visible());
    }

    #[test]
    fn unavailable_audio_tracks_are_marked_with_the_reason_and_never_picked() {
        use lumina_video_core::player_api::Track;
        let (mut pb, d, mut c) = playing("movie-1");
        let mut a1 = Track::new(0, "audio");
        a1.lang = Some("English".into());
        a1.codec = Some("TrueHD".into());
        a1.title = Some("TrueHD Atmos 7.1".into());
        a1.channels = Some(8);
        a1.unavailable = Some("No decoder here".into());
        let mut a2 = Track::new(1, "audio");
        a2.lang = Some("English".into());
        a2.codec = Some("AAC".into());
        a2.channels = Some(2);
        a2.selected = true;
        pb.push_event(PlayerEvent::Tracks(vec![a1, a2]));
        pb.tick(&d);
        let s = pb.session.as_ref().unwrap();
        let items = c.menu_items(Menu::Audio, s);
        assert_eq!(items[0].disabled.as_deref(), Some("No decoder here"));
        assert!(items[1].disabled.is_none());
        assert!(items[0].detail.contains("TrueHD (Atmos core)"));
        let before = actions(&pb).len();
        c.pick(Menu::Audio, 0, &mut pb, &d);
        assert_eq!(actions(&pb).len(), before);
    }
}
