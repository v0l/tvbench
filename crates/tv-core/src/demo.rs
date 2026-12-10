use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;

use crate::media::*;
use crate::provider::*;

mod stress;
pub use stress::STRESS_TYPE;

pub const DEMO_ID: &str = "demo";

struct State {
    resume: HashMap<String, u32>,
    watched: HashMap<String, bool>,
    favourite: HashMap<String, bool>,
}

pub struct Demo {
    id: String,
    items: Vec<MediaItem>,
    programs: Vec<Programme>,
    state: Mutex<State>,
    session_log: Option<std::sync::Arc<Mutex<Vec<String>>>>,
}

const MOVIES: &[(&str, u16, u32, &str, &str, &str)] = &[
    (
        "Evening Orchestra",
        2023,
        118,
        "Drama",
        "PG",
        "A conductor returns to her home town to save the failing orchestra that raised her.",
    ),
    (
        "The Long Way Round Through the Northern Provinces and Back Again",
        2019,
        142,
        "Adventure",
        "12",
        "Two sisters cross a continent by rail to deliver a letter that is forty years late.",
    ),
    (
        "Salt and Signal",
        2021,
        96,
        "Thriller",
        "15",
        "A radio operator on a remote island hears a voice that should not be there.",
    ),
    (
        "Paper Harbour",
        2017,
        104,
        "Family",
        "U",
        "A boy folds a fleet of boats and finds the harbour town folds back.",
    ),
    (
        "Quiet Machines",
        2024,
        127,
        "Science fiction",
        "12",
        "The last repair technician in a flooded city keeps the old robots running.",
    ),
    (
        "Midnight Bakery",
        2020,
        89,
        "Comedy",
        "PG",
        "Three strangers share one oven and one very long night.",
    ),
    (
        "Glass Meridian",
        2022,
        133,
        "Mystery",
        "15",
        "A surveyor measures the same line twice and gets two different countries.",
    ),
    (
        "Winter Kitchen",
        2018,
        101,
        "Drama",
        "PG",
        "A family restaurant survives one last season in the mountains.",
    ),
];

fn art(seed: u64, with_backdrop: bool) -> Vec<Image> {
    let mut v = vec![Image {
        kind: ImageKind::Poster,
        url: None,
        blurhash: None,
        accent: None,
        size: Some((1000, 1500)),
        seed,
    }];
    if with_backdrop {
        v.push(Image {
            kind: ImageKind::Thumb,
            url: None,
            blurhash: None,
            accent: None,
            size: Some((1920, 1080)),
            seed: seed ^ 0x7f4a_7c15,
        });
        v.push(Image {
            kind: ImageKind::Backdrop,
            url: None,
            blurhash: None,
            accent: None,
            size: Some((1920, 1080)),
            seed: seed ^ 0x9e37_79b9,
        });
    }
    v
}

fn mid(s: &str) -> MediaId {
    MediaId::new(DEMO_ID, s)
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

impl Demo {
    pub fn new() -> Self {
        Self::with_id(DEMO_ID)
    }

    pub fn with_id(id: &str) -> Self {
        let mut items: Vec<MediaItem> = Vec::new();
        for (i, (title, year, mins, genre, rating, over)) in MOVIES.iter().enumerate() {
            let key = format!("movie-{}", i + 1);
            let mut m = MediaItem::new(mid(&key), MediaKind::Movie, *title);
            m.year = Some(*year);
            m.runtime_secs = Some(mins * 60);
            m.genres = vec![genre.to_string()];
            m.content_rating = Some(rating.to_string());
            m.overview = Some(over.to_string());
            m.rating = Some(6.5 + (i as f32) * 0.3);
            m.cast = vec![
                "Mara Ellison".into(),
                "Tobias Rye".into(),
                "Anan Vos".into(),
            ];
            m.language = Some("en".into());
            m.artwork = art(fnv(&key), true);
            if i == 0 {
                m.resume_secs = Some(41 * 60);
            }
            if i == 3 {
                m.colour = Some(crate::colour::ColourInfo::new(
                    crate::colour::VideoRange::Hdr10,
                ));
                m.media = crate::badges::MediaInfo {
                    video: Some(crate::badges::VideoInfo {
                        width: Some(3840),
                        height: Some(2160),
                        codec: Some("hevc".into()),
                    }),
                    audio: vec![crate::badges::AudioInfo {
                        codec: Some("truehd".into()),
                        channels: Some(8),
                        spatial: Some("DolbyAtmos".into()),
                        default: true,
                        ..Default::default()
                    }],
                    subtitles: Vec::new(),
                };
            }
            if i == 0 {
                m.media = crate::badges::MediaInfo {
                    video: Some(crate::badges::VideoInfo {
                        width: Some(720),
                        height: Some(480),
                        codec: Some("h264".into()),
                    }),
                    audio: vec![crate::badges::AudioInfo {
                        codec: Some("aac".into()),
                        channels: Some(2),
                        default: true,
                        ..Default::default()
                    }],
                    subtitles: Vec::new(),
                };
            }
            if i == 1 {
                m.media = crate::badges::MediaInfo {
                    video: Some(crate::badges::VideoInfo {
                        width: Some(1920),
                        height: Some(1080),
                        codec: Some("h264".into()),
                    }),
                    audio: vec![crate::badges::AudioInfo {
                        codec: Some("ac3".into()),
                        channels: Some(6),
                        default: true,
                        ..Default::default()
                    }],
                    subtitles: Vec::new(),
                };
            }
            if i == 2 {
                m.resume_secs = Some(12 * 60);
            }
            items.push(m);
        }

        let mut show = MediaItem::new(mid("show-1"), MediaKind::Show, "Lighthouse Row");
        show.year = Some(2022);
        show.genres = vec!["Drama".into()];
        show.content_rating = Some("12".into());
        show.overview = Some(
            "Four keepers, one coastline and a logbook that keeps getting longer.".to_string(),
        );
        show.child_count = Some(2);
        show.artwork = art(fnv("show-1"), true);
        show.next_up = Some("S1 E3".into());
        items.push(show);
        for s in 1..=2u32 {
            let sid = format!("show-1-s{s}");
            let mut season = MediaItem::new(mid(&sid), MediaKind::Season, format!("Season {s}"));
            season.parent = Some(mid("show-1"));
            season.season_number = Some(s);
            season.child_count = Some(4);
            season.artwork = art(fnv(&sid), false);
            items.push(season);
            for e in 1..=4u32 {
                let eid = format!("show-1-s{s}e{e}");
                let mut ep = MediaItem::new(
                    mid(&eid),
                    MediaKind::Episode,
                    format!("Episode {e}: {}", EPISODE_TITLES[(e as usize - 1) % 4]),
                );
                ep.parent = Some(mid(&sid));
                ep.season_number = Some(s);
                ep.episode_number = Some(e);
                ep.runtime_secs = Some(44 * 60);
                ep.year = Some(2021 + s as u16);
                ep.artwork = vec![Image {
                    kind: ImageKind::Thumb,
                    url: None,
                    blurhash: None,
                    accent: None,
                    size: None,
                    seed: fnv(&eid),
                }];
                if s == 1 && e == 3 {
                    ep.resume_secs = Some(20 * 60);
                }
                if s == 1 && e < 3 {
                    ep.watched = true;
                }
                items.push(ep);
            }
        }

        let mut anime = MediaItem::new(mid("anime-1"), MediaKind::Anime, "Cloud Cartographers");
        anime.year = Some(2020);
        anime.genres = vec!["Fantasy".into()];
        anime.content_rating = Some("12".into());
        anime.overview = Some(
            "Apprentice mapmakers chart the sky islands before the winter winds close the routes."
                .to_string(),
        );
        anime.child_count = Some(24);
        anime.audio = vec![AudioLang::Sub, AudioLang::Dub];
        anime.language = Some("ja".into());
        anime.artwork = art(fnv("anime-1"), true);
        anime.next_up = Some("E13".into());
        items.push(anime);
        for n in 1..=24u32 {
            let season = if n <= 12 { 1 } else { 2 };
            let in_season = if n <= 12 { n } else { n - 12 };
            let eid = format!("anime-1-e{n}");
            let mut ep = MediaItem::new(
                mid(&eid),
                MediaKind::Episode,
                format!("Episode {n}: {}", ANIME_TITLES[(n as usize - 1) % 6]),
            );
            ep.parent = Some(mid("anime-1"));
            ep.season_number = Some(season);
            ep.episode_number = Some(in_season);
            ep.absolute_number = Some(n);
            ep.runtime_secs = Some(24 * 60);
            ep.audio = vec![AudioLang::Sub, AudioLang::Dub];
            ep.artwork = vec![Image {
                kind: ImageKind::Thumb,
                url: None,
                blurhash: None,
                accent: None,
                size: None,
                seed: fnv(&eid),
            }];
            if n < 13 {
                ep.watched = true;
            }
            items.push(ep);
        }

        let mut album = MediaItem::new(mid("album-1"), MediaKind::Album, "Tidal Pools");
        album.subtitle = Some("Nell Harbour".into());
        album.year = Some(2021);
        album.genres = vec!["Ambient".into()];
        album.child_count = Some(5);
        album.artwork = art(fnv("album-1"), false);
        items.push(album);
        for t in 1..=5u32 {
            let tid = format!("album-1-t{t}");
            let mut tr = MediaItem::new(
                mid(&tid),
                MediaKind::Track,
                TRACK_TITLES[t as usize - 1].to_string(),
            );
            tr.parent = Some(mid("album-1"));
            tr.episode_number = Some(t);
            tr.runtime_secs = Some(180 + t * 25);
            tr.artwork = art(fnv("album-1"), false);
            items.push(tr);
        }

        for (i, (title, number)) in CHANNELS.iter().enumerate() {
            let key = format!("channel-{}", i + 1);
            let mut c = MediaItem::new(mid(&key), MediaKind::Channel, *title);
            c.subtitle = Some(format!("Channel {}", number));
            c.live = true;
            c.artwork = art(fnv(&key), false);
            items.push(c);
        }

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let anchor = now - now.rem_euclid(1800);
        let programs: Vec<Programme> = PROGRAMS
            .iter()
            .enumerate()
            .map(|(i, (title, _mins, _over))| {
                Programme::new(
                    mid(&format!("channel-{}", i % CHANNELS.len() + 1)),
                    *title,
                    anchor + (i as i64) * 1800,
                    anchor + (i as i64 + 1) * 1800,
                )
            })
            .collect();

        let mut demo = Demo {
            id: id.to_string(),
            items,
            programs,
            state: Mutex::new(State {
                resume: HashMap::new(),
                watched: HashMap::new(),
                favourite: HashMap::new(),
            }),
            session_log: None,
        };
        demo.rename(id);
        demo
    }

    pub fn with_session_log(mut self, log: std::sync::Arc<Mutex<Vec<String>>>) -> Self {
        self.session_log = Some(log);
        self
    }

    fn log_session(&self, what: &str, id: &MediaId, secs: f64) {
        if let Some(l) = &self.session_log {
            l.lock()
                .unwrap()
                .push(format!("{what} {} {}", id.id, secs as u32));
        }
    }

    fn rename(&mut self, id: &str) {
        if id == DEMO_ID {
            return;
        }
        for it in &mut self.items {
            it.id.provider = id.to_string();
            if let Some(p) = &mut it.parent {
                p.provider = id.to_string();
            }
        }
        for p in &mut self.programs {
            p.channel.provider = id.to_string();
        }
    }

    fn lookup(&self, id: &MediaId) -> ProviderResult<&MediaItem> {
        if id.provider != self.id {
            return Err(ProviderError::NotFound);
        }
        self.items
            .iter()
            .find(|i| i.id == *id)
            .ok_or(ProviderError::NotFound)
    }

    fn overlay(&self, it: &MediaItem) -> MediaItem {
        let st = self.state.lock().unwrap();
        let mut m = it.clone();
        if let Some(r) = st.resume.get(&m.id.id) {
            m.resume_secs = if *r == 0 { None } else { Some(*r) };
        }
        if let Some(w) = st.watched.get(&m.id.id) {
            m.watched = *w;
        }
        if let Some(f) = st.favourite.get(&m.id.id) {
            m.favourite = *f;
        }
        m
    }

    fn top_level(&self, kind: &MediaKind) -> Vec<MediaItem> {
        self.items
            .iter()
            .filter(|i| &i.kind == kind && i.parent.is_none())
            .map(|i| self.overlay(i))
            .collect()
    }

    fn children_of(&self, id: &MediaId) -> Vec<MediaItem> {
        self.items
            .iter()
            .filter(|i| i.parent.as_ref() == Some(id))
            .map(|i| self.overlay(i))
            .collect()
    }

    fn row(&self, row: &str) -> ProviderResult<Vec<MediaItem>> {
        match row {
            "continue" => {
                let mut v: Vec<MediaItem> = self
                    .items
                    .iter()
                    .map(|i| self.overlay(i))
                    .filter(|i| i.resume_secs.is_some() && !i.watched && i.kind != MediaKind::Track)
                    .collect();
                v.sort_by_key(|i| i.id.id.clone());
                Ok(v)
            }
            "next_up" => Ok(self
                .items
                .iter()
                .filter(|i| i.next_up.is_some())
                .map(|i| self.overlay(i))
                .collect()),
            "latest" => {
                let mut v: Vec<MediaItem> = self
                    .items
                    .iter()
                    .filter(|i| i.parent.is_none() && i.kind != MediaKind::Track)
                    .map(|i| self.overlay(i))
                    .collect();
                v.sort_by_key(|i| std::cmp::Reverse(i.year));
                v.truncate(10);
                Ok(v)
            }
            "movies" => Ok(self.top_level(&MediaKind::Movie)),
            "shows" => Ok(self.top_level(&MediaKind::Show)),
            "anime" => Ok(self.top_level(&MediaKind::Anime)),
            "music" => Ok(self.top_level(&MediaKind::Album)),
            "live" => Ok(self
                .items
                .iter()
                .filter(|i| i.kind == MediaKind::Channel)
                .map(|i| self.overlay(i))
                .collect()),
            _ => Err(ProviderError::NotFound),
        }
    }
}

const EPISODE_TITLES: [&str; 4] = ["The Logbook", "Low Tide", "A Light Goes Out", "Supply Boat"];
const ANIME_TITLES: [&str; 6] = [
    "First Chart",
    "The Wind Below",
    "Island of Bells",
    "Cold Current",
    "Borrowed Compass",
    "The Long Descent",
];
const TRACK_TITLES: [&str; 5] = ["Low Water", "Anemone", "Kelp Light", "Slack Tide", "Return"];

const CHANNELS: &[(&str, &str)] = &[
    ("Harbour Weather", "101"),
    ("Coastal Nature", "102"),
    ("Lighthouse Music", "103"),
];

const PROGRAMS: &[(&str, u32, &str)] = &[
    (
        "Harbour Forecast",
        30,
        "The week ahead, seen from the pier.",
    ),
    ("Tide Tables", 30, "When the water comes and goes."),
    ("Gannet Cam Live", 30, "The cliff colony, uninterrupted."),
    ("Salt Marsh Walk", 30, "A slow walk along the boardwalk."),
    ("Night Shift", 30, "Who keeps the buoys lit."),
    ("Morning Playlist", 30, "Ambient picks for a slow start."),
    ("Radio Hour", 30, "One hour, one theme."),
    ("Evening Set", 30, "Long form ambient for the dark."),
];

fn paged(all: Vec<MediaItem>, page: &PageRequest) -> ProviderResult<Page<MediaItem>> {
    let start = match &page.cursor {
        None => 0,
        Some(c) => c.parse::<usize>().map_err(|_| ProviderError::NotFound)?,
    };
    let total = all.len();
    let end = (start + page.limit.max(1)).min(total);
    let items = all.get(start..end).unwrap_or(&[]).to_vec();
    Ok(Page {
        items,
        total: Some(total),
        next: if end < total {
            Some(end.to_string())
        } else {
            None
        },
    })
}

#[async_trait]
impl Provider for Demo {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        "Demo library"
    }

    fn capabilities(&self) -> Vec<Capability> {
        vec![
            Capability::Browse,
            Capability::Search,
            Capability::Details,
            Capability::Playable,
            Capability::Progress,
            Capability::Tracks,
            Capability::Chapters,
            Capability::Quality,
            Capability::Segments,
            Capability::Trickplay,
            Capability::PlaySession,
            Capability::Live,
        ]
    }

    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        ctx.cancel.check()?;
        Ok(Health::Ok)
    }

    fn browse(&self) -> Option<&dyn Browse> {
        Some(self)
    }
    fn search(&self) -> Option<&dyn Search> {
        Some(self)
    }
    fn details(&self) -> Option<&dyn DetailsCap> {
        Some(self)
    }
    fn playable(&self) -> Option<&dyn Playable> {
        Some(self)
    }
    fn progress(&self) -> Option<&dyn Progress> {
        Some(self)
    }
    fn live(&self) -> Option<&dyn Live> {
        Some(self)
    }
    fn tracks(&self) -> Option<&dyn crate::playback::Tracks> {
        Some(self)
    }
    fn chapters(&self) -> Option<&dyn crate::playback::Chapters> {
        Some(self)
    }
    fn quality(&self) -> Option<&dyn crate::playback::Quality> {
        Some(self)
    }
    fn segments(&self) -> Option<&dyn crate::playback::Segments> {
        Some(self)
    }
    fn trickplay(&self) -> Option<&dyn crate::playback::TrickplayCap> {
        Some(self)
    }
    fn play_session(&self) -> Option<&dyn crate::playback::PlaySession> {
        Some(self)
    }
}

fn demo_stream_info(option: &str) -> crate::playback::StreamInfo {
    use crate::playback::{PlayMethod, StreamInfo};
    let (h, rate, method, reason) = match option {
        "direct" => (1080, 8_000_000, PlayMethod::DirectPlay, None),
        "1080" => (1080, 8_000_000, PlayMethod::Transcode, Some("bitrate cap")),
        _ => (480, 1_500_000, PlayMethod::Transcode, Some("bitrate cap")),
    };
    StreamInfo {
        container: Some("mp4".into()),
        video_codec: Some("h264".into()),
        audio_codec: Some("aac".into()),
        width: Some(h * 16 / 9),
        height: Some(h),
        bitrate: Some(rate),
        method,
        reason: reason.map(str::to_string),
        colour: Some(crate::colour::ColourInfo::sdr()),
        video_profile: Some("High".into()),
        video_level: Some(4.0),
        frame_rate: Some(24.0),
        bit_depth: Some(8),
    }
}

#[async_trait]
impl crate::playback::Tracks for Demo {
    async fn tracks(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<crate::playback::TrackList> {
        use crate::playback::*;
        ctx.cancel.check()?;
        let item = self.lookup(id)?;
        if !item.kind.is_playable() {
            return Err(ProviderError::Unsupported);
        }
        Ok(TrackList {
            audio: vec![
                AudioTrackInfo {
                    id: "a1".into(),
                    language: Some("en".into()),
                    title: Some("English".into()),
                    codec: Some("eac3".into()),
                    channels: Some(6),
                    default: true,
                },
                AudioTrackInfo {
                    id: "a2".into(),
                    language: Some("ja".into()),
                    title: Some("Japanese".into()),
                    codec: Some("aac".into()),
                    channels: Some(2),
                    default: false,
                },
            ],
            subtitles: vec![SubtitleTrackInfo {
                id: "s1".into(),
                language: Some("en".into()),
                title: Some("English".into()),
                codec: Some("subrip".into()),
                default: false,
                forced: false,
                sdh: true,
                external: false,
                text_based: true,
                url: None,
            }],
        })
    }
}

#[async_trait]
impl crate::playback::Chapters for Demo {
    async fn chapters(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<Vec<crate::playback::ChapterInfo>> {
        use crate::playback::ChapterInfo;
        ctx.cancel.check()?;
        let item = self.lookup(id)?;
        let half = item.runtime_secs.unwrap_or(600) / 2;
        Ok(vec![
            ChapterInfo {
                title: "Opening".into(),
                start_secs: 0,
                image_url: None,
            },
            ChapterInfo {
                title: "Middle".into(),
                start_secs: half,
                image_url: None,
            },
        ])
    }
}

#[async_trait]
impl crate::playback::Quality for Demo {
    async fn quality(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<crate::playback::QualityOptions> {
        use crate::playback::*;
        ctx.cancel.check()?;
        self.lookup(id)?;
        let opt = |id: &str, label: &str, rate: Option<u64>, h: Option<u32>, direct: bool| {
            QualityOption {
                id: id.into(),
                label: label.into(),
                max_bitrate: rate,
                width: h.map(|h| h * 16 / 9),
                height: h,
                direct,
            }
        };
        Ok(QualityOptions {
            options: vec![
                opt("direct", "Direct play", None, None, true),
                opt("1080", "1080p 8 Mbps", Some(8_000_000), Some(1080), false),
                opt("480", "480p 1.5 Mbps", Some(1_500_000), Some(480), false),
            ],
            current: demo_stream_info("direct"),
            selected: "direct".into(),
            can_transcode: true,
        })
    }

    async fn stream_with(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        option: &str,
        start_secs: u32,
    ) -> ProviderResult<(Stream, crate::playback::StreamInfo)> {
        ctx.cancel.check()?;
        let transcode = crate::outlook::TranscodeTarget::parse(option);
        if !matches!(option, "direct" | "1080" | "480") && transcode.is_none() {
            return Err(ProviderError::Other(format!("unknown option {option}")));
        }
        let mut s = Playable::streams(self, ctx, id)
            .await?
            .into_iter()
            .next()
            .ok_or(ProviderError::NotFound)?;
        s.url = format!("{}?q={option}", s.url);
        s.resume_secs = start_secs;
        let mut info = demo_stream_info(if transcode.is_some() { "1080" } else { option });
        if let Some(t) = transcode {
            info.video_codec = Some(t.codec);
            info.width = Some(t.width);
            info.height = Some(t.height);
            info.reason = Some("no hardware decoder for the original".into());
        }
        Ok((s, info))
    }
}

#[async_trait]
impl crate::playback::Segments for Demo {
    async fn segments(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<Vec<crate::playback::Segment>> {
        use crate::playback::{Segment, SegmentKind};
        ctx.cancel.check()?;
        let item = self.lookup(id)?;
        let run = item.runtime_secs.unwrap_or(600) as f64;
        Ok(vec![
            Segment {
                kind: SegmentKind::Intro,
                start_secs: 30.0,
                end_secs: 90.0,
            },
            Segment {
                kind: SegmentKind::Credits,
                start_secs: run - 60.0,
                end_secs: run,
            },
        ])
    }
}

#[async_trait]
impl crate::playback::TrickplayCap for Demo {
    async fn trickplay(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<Option<crate::playback::Trickplay>> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        Ok(Some(crate::playback::Trickplay {
            sheet_urls: vec![format!("demo://{}/trickplay/0", id.id)],
            interval_ms: 10_000,
            tile_columns: 10,
            tile_rows: 10,
            thumb_width: 32,
            thumb_height: 18,
            thumbnail_count: 100,
        }))
    }
}

#[async_trait]
impl crate::playback::PlaySession for Demo {
    async fn started(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        state: crate::playback::SessionState,
    ) -> ProviderResult<()> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        self.log_session("started", id, state.position_secs);
        Ok(())
    }

    async fn progressed(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        state: crate::playback::SessionState,
    ) -> ProviderResult<()> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        self.log_session("progressed", id, state.position_secs);
        self.state
            .lock()
            .unwrap()
            .resume
            .insert(id.id.clone(), state.position_secs as u32);
        Ok(())
    }

    async fn stopped(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        state: crate::playback::SessionState,
    ) -> ProviderResult<()> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        self.log_session("stopped", id, state.position_secs);
        self.state
            .lock()
            .unwrap()
            .resume
            .insert(id.id.clone(), state.position_secs as u32);
        Ok(())
    }
}

#[async_trait]
impl Browse for Demo {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        ctx.cancel.check()?;
        Ok(vec![
            Section {
                id: "movies".into(),
                title: "Movies".into(),
                kind: MediaKind::Movie,
            },
            Section {
                id: "shows".into(),
                title: "Shows".into(),
                kind: MediaKind::Show,
            },
            Section {
                id: "anime".into(),
                title: "Anime".into(),
                kind: MediaKind::Anime,
            },
            Section {
                id: "music".into(),
                title: "Music".into(),
                kind: MediaKind::Album,
            },
        ])
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        ctx.cancel.check()?;
        paged(self.row(section)?, &page)
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        ctx.cancel.check()?;
        let row = |id: &str, title: &str, role: RowRole, kind: MediaKind| HomeRow {
            id: id.into(),
            title: title.into(),
            role,
            kind,
        };
        Ok(vec![
            row(
                "continue",
                "Continue watching",
                RowRole::ContinueWatching,
                MediaKind::Movie,
            ),
            row("next_up", "Next up", RowRole::NextUp, MediaKind::Show),
            row(
                "latest",
                "Recently added",
                RowRole::Latest,
                MediaKind::Movie,
            ),
            row("movies", "Movies", RowRole::Collection, MediaKind::Movie),
            row("shows", "Shows", RowRole::Collection, MediaKind::Show),
            row("anime", "Anime", RowRole::Collection, MediaKind::Anime),
            row("music", "Music", RowRole::Collection, MediaKind::Album),
            row("live", "Live TV", RowRole::Collection, MediaKind::Channel),
        ])
    }

    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        ctx.cancel.check()?;
        paged(self.row(row)?, &page)
    }
}

#[async_trait]
impl Search for Demo {
    async fn search(
        &self,
        ctx: &Ctx,
        query: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        ctx.cancel.check()?;
        let q = query.trim();
        if q.is_empty() {
            return paged(Vec::new(), &page);
        }
        let hits: Vec<MediaItem> = crate::text_match::rank(
            q,
            self.items
                .iter()
                .filter(|i| i.parent.is_none() && i.kind != MediaKind::Track),
            |i| i.title.as_str(),
            |i| i.genres.as_slice(),
        )
        .into_iter()
        .map(|i| self.overlay(i))
        .collect();
        paged(hits, &page)
    }

    async fn names(&self, _ctx: &Ctx) -> Vec<String> {
        self.items
            .iter()
            .filter(|i| i.parent.is_none() && i.kind != MediaKind::Track)
            .map(|i| i.title.clone())
            .collect()
    }
}

#[async_trait]
impl DetailsCap for Demo {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        ctx.cancel.check()?;
        let item = self.overlay(self.lookup(id)?);
        let children = self.children_of(id);
        let similar = self
            .top_level(&item.kind)
            .into_iter()
            .filter(|i| i.id != item.id)
            .take(8)
            .collect();
        Ok(Details {
            item,
            children,
            similar,
        })
    }
}

#[async_trait]
impl Playable for Demo {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        ctx.cancel.check()?;
        let item = self.overlay(self.lookup(id)?);
        if !item.kind.is_playable() {
            return Err(ProviderError::Unsupported);
        }
        Ok(vec![Stream {
            url: format!("demo://{}", item.id.id),
            headers: Vec::new(),
            container: Some("mp4".into()),
            audio: vec![AudioTrack {
                id: "a1".into(),
                language: Some("en".into()),
                title: Some("English".into()),
                default: true,
            }],
            subtitles: vec![SubtitleTrack {
                id: "s1".into(),
                language: Some("en".into()),
                title: Some("English".into()),
                default: false,
                forced: false,
            }],
            chapters: vec![
                Chapter {
                    title: "Opening".into(),
                    start_secs: 0,
                },
                Chapter {
                    title: "Middle".into(),
                    start_secs: item.runtime_secs.unwrap_or(600) / 2,
                },
            ],
            resume_secs: item.resume_secs.unwrap_or(0),
            colour: Some(item.colour.unwrap_or_else(crate::colour::ColourInfo::sdr)),
            live: item.is_live(),
            audio_only: false,
        }])
    }
}

#[async_trait]
impl Progress for Demo {
    async fn report(&self, ctx: &Ctx, id: &MediaId, report: ProgressReport) -> ProviderResult<()> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        let mut st = self.state.lock().unwrap();
        if report.finished {
            st.resume.insert(id.id.clone(), 0);
            st.watched.insert(id.id.clone(), true);
        } else {
            st.resume.insert(id.id.clone(), report.position_secs);
        }
        Ok(())
    }

    async fn set_watched(&self, ctx: &Ctx, id: &MediaId, watched: bool) -> ProviderResult<()> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        self.state
            .lock()
            .unwrap()
            .watched
            .insert(id.id.clone(), watched);
        Ok(())
    }

    async fn set_favourite(&self, ctx: &Ctx, id: &MediaId, favourite: bool) -> ProviderResult<()> {
        ctx.cancel.check()?;
        self.lookup(id)?;
        self.state
            .lock()
            .unwrap()
            .favourite
            .insert(id.id.clone(), favourite);
        Ok(())
    }
}

#[async_trait]
impl Live for Demo {
    async fn channels(&self, ctx: &Ctx) -> ProviderResult<Vec<Channel>> {
        ctx.cancel.check()?;
        Ok(self
            .items
            .iter()
            .filter(|i| i.kind == MediaKind::Channel)
            .map(|i| {
                let item = self.overlay(i);
                let number = item.subtitle.clone();
                Channel {
                    item,
                    number,
                    tuned_to: None,
                    radio: false,
                    lcn: None,
                    bouquets: Vec::new(),
                    hd: false,
                }
            })
            .collect())
    }

    async fn guide(&self, ctx: &Ctx, channel: &MediaId) -> ProviderResult<Vec<Programme>> {
        ctx.cancel.check()?;
        self.lookup(channel)?;
        Ok(self
            .programs
            .iter()
            .filter(|p| &p.channel == channel)
            .cloned()
            .collect())
    }
}
