use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Movie,
    Show,
    Season,
    Episode,
    Anime,
    Music,
    Album,
    Track,
    Photo,
    Channel,
    Collection,
    Other(String),
}

impl MediaKind {
    pub fn is_playable(&self) -> bool {
        matches!(
            self,
            MediaKind::Movie
                | MediaKind::Episode
                | MediaKind::Track
                | MediaKind::Music
                | MediaKind::Channel
                | MediaKind::Photo
        )
    }

    pub fn has_children(&self) -> bool {
        matches!(
            self,
            MediaKind::Show
                | MediaKind::Season
                | MediaKind::Anime
                | MediaKind::Album
                | MediaKind::Collection
        )
    }

    pub fn is_poster_shaped(&self) -> bool {
        !matches!(
            self,
            MediaKind::Episode | MediaKind::Channel | MediaKind::Photo | MediaKind::Track
        )
    }

    pub fn label(&self) -> &str {
        match self {
            MediaKind::Movie => "Movie",
            MediaKind::Show => "Show",
            MediaKind::Season => "Season",
            MediaKind::Episode => "Episode",
            MediaKind::Anime => "Anime",
            MediaKind::Music => "Music",
            MediaKind::Album => "Album",
            MediaKind::Track => "Track",
            MediaKind::Photo => "Photo",
            MediaKind::Channel => "Channel",
            MediaKind::Collection => "Collection",
            MediaKind::Other(s) => s,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MediaId {
    pub provider: String,
    pub id: String,
}

impl MediaId {
    pub fn new(provider: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            id: id.into(),
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let (p, i) = s.split_once(':')?;
        if p.is_empty() || i.is_empty() {
            return None;
        }
        Some(Self::new(p, i))
    }
}

impl fmt::Display for MediaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.provider, self.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageKind {
    Poster,
    Backdrop,
    Logo,
    Thumb,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Image {
    pub kind: ImageKind,
    pub url: Option<String>,
    pub blurhash: Option<String>,
    pub accent: Option<[u8; 3]>,
    pub seed: u64,
    #[serde(default)]
    pub size: Option<(u32, u32)>,
}

pub const CROP_TOLERANCE: f32 = 0.15;

impl Image {
    pub fn aspect(&self) -> f32 {
        match self.size {
            Some((w, h)) if w > 0 && h > 0 => w as f32 / h as f32,
            _ => match self.kind {
                ImageKind::Poster => 2.0 / 3.0,
                ImageKind::Thumb | ImageKind::Backdrop => 16.0 / 9.0,
                ImageKind::Logo => 4.0,
            },
        }
    }

    pub fn pixels(&self) -> u64 {
        self.size.map(|(w, h)| w as u64 * h as u64).unwrap_or(0)
    }

    pub fn needs_crop(&self, tile_aspect: f32) -> bool {
        (self.aspect() / tile_aspect.max(0.01)).ln().abs() > (1.0 + CROP_TOLERANCE).ln()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioLang {
    Sub,
    Dub,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: MediaId,
    pub kind: MediaKind,
    pub title: String,
    pub subtitle: Option<String>,
    pub overview: Option<String>,
    pub year: Option<u16>,
    pub runtime_secs: Option<u32>,
    pub rating: Option<f32>,
    pub content_rating: Option<String>,
    pub language: Option<String>,
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    pub artwork: Vec<Image>,
    pub parent: Option<MediaId>,
    pub season_number: Option<u32>,
    pub episode_number: Option<u32>,
    pub absolute_number: Option<u32>,
    pub child_count: Option<u32>,
    pub audio: Vec<AudioLang>,
    pub resume_secs: Option<u32>,
    pub live: bool,
    pub watched: bool,
    pub favourite: bool,
    pub next_up: Option<String>,
    pub colour: Option<crate::colour::ColourInfo>,
    #[serde(default)]
    pub media: crate::badges::MediaInfo,
    #[serde(default)]
    pub metadata_from: Option<String>,
}

impl MediaItem {
    pub fn new(id: MediaId, kind: MediaKind, title: impl Into<String>) -> Self {
        Self {
            id,
            kind,
            title: title.into(),
            subtitle: None,
            overview: None,
            year: None,
            runtime_secs: None,
            rating: None,
            content_rating: None,
            language: None,
            genres: Vec::new(),
            cast: Vec::new(),
            artwork: Vec::new(),
            parent: None,
            season_number: None,
            episode_number: None,
            absolute_number: None,
            child_count: None,
            audio: Vec::new(),
            resume_secs: None,
            live: false,
            watched: false,
            favourite: false,
            next_up: None,
            colour: None,
            media: crate::badges::MediaInfo::default(),
            metadata_from: None,
        }
    }

    pub fn badges(&self) -> crate::badges::MediaBadges {
        crate::badges::MediaBadges::new(&self.media, self.colour.as_ref())
    }

    pub fn image(&self, kind: ImageKind) -> Option<&Image> {
        self.artwork.iter().find(|i| i.kind == kind)
    }

    pub fn pick_image(&self, tile_aspect: f32) -> Option<&Image> {
        let tile = tile_aspect.max(0.01);
        self.artwork
            .iter()
            .filter(|i| i.kind != ImageKind::Logo)
            .min_by(|a, b| {
                let da = (a.aspect() / tile).ln().abs();
                let db = (b.aspect() / tile).ln().abs();
                da.partial_cmp(&db)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(b.pixels().cmp(&a.pixels()))
            })
    }

    pub fn is_live(&self) -> bool {
        self.live || self.kind == MediaKind::Channel
    }

    pub fn progress(&self) -> Option<f32> {
        let rt = self.runtime_secs? as f32;
        let at = self.resume_secs? as f32;
        if rt <= 0.0 {
            return None;
        }
        Some((at / rt).clamp(0.0, 1.0))
    }

    pub fn art_seed(&self) -> u64 {
        self.artwork
            .first()
            .map(|a| a.seed)
            .unwrap_or_else(|| fnv(&self.id.to_string()))
    }

    pub fn meta_line(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.live
            && let Some(s) = &self.subtitle
        {
            parts.push(s.clone());
        }
        if let Some(y) = self.year {
            parts.push(y.to_string());
        }
        if let Some(r) = self.runtime_secs {
            let m = r / 60;
            if m >= 60 {
                parts.push(format!("{} h {} min", m / 60, m % 60));
            } else if m == 0 {
                parts.push(format!("{r} s"));
            } else {
                parts.push(format!("{m} min"));
            }
        }
        if let Some(c) = &self.child_count {
            match self.kind {
                MediaKind::Show => parts.push(crate::count::counted(*c, "season")),
                MediaKind::Anime => parts.push(crate::count::counted(*c, "episode")),
                MediaKind::Album => parts.push(crate::count::counted(*c, "track")),
                _ => {}
            }
        }
        if let Some(c) = &self.content_rating {
            parts.push(format!("Rated {c}"));
        }
        if let Some(g) = self.genres.first() {
            parts.push(g.clone());
        }
        parts.join("   ")
    }
}

pub fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioTrack {
    pub id: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub default: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubtitleTrack {
    pub id: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub default: bool,
    pub forced: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub title: String,
    pub start_secs: u32,
}

impl Stream {
    pub fn direct(url: impl Into<String>) -> Stream {
        Stream {
            url: url.into(),
            headers: Vec::new(),
            container: None,
            audio: Vec::new(),
            subtitles: Vec::new(),
            chapters: Vec::new(),
            resume_secs: 0,
            colour: None,
            live: false,
            audio_only: false,
        }
    }

    pub fn live(mut self) -> Stream {
        self.live = true;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stream {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub container: Option<String>,
    pub audio: Vec<AudioTrack>,
    pub subtitles: Vec<SubtitleTrack>,
    pub chapters: Vec<Chapter>,
    pub resume_secs: u32,
    pub colour: Option<crate::colour::ColourInfo>,
    pub live: bool,
    #[serde(default)]
    pub audio_only: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub item: MediaItem,
    pub number: Option<String>,
    #[serde(default)]
    pub tuned_to: Option<String>,
    #[serde(default)]
    pub radio: bool,
    #[serde(default)]
    pub lcn: Option<u32>,
    #[serde(default)]
    pub bouquets: Vec<String>,
    #[serde(default)]
    pub hd: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalReading {
    pub locked: bool,
    pub strength: u8,
    pub quality: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontendRow {
    pub index: u32,
    pub name: String,
    pub kind: String,
    pub in_use: bool,
    pub freq_mhz: u32,
    pub reading: SignalReading,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Programme {
    pub channel: MediaId,
    pub title: String,
    pub start_secs: i64,
    pub end_secs: i64,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub rating: String,
    #[serde(default)]
    pub crid_series: String,
    #[serde(default)]
    pub crid_episode: String,
}

impl Programme {
    pub fn new(channel: MediaId, title: impl Into<String>, start_secs: i64, end_secs: i64) -> Self {
        Self {
            channel,
            title: title.into(),
            start_secs,
            end_secs,
            description: String::new(),
            genre: String::new(),
            rating: String::new(),
            crid_series: String::new(),
            crid_episode: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_show_with_one_season_says_season_and_not_seasons() {
        use super::{MediaId, MediaItem, MediaKind};
        for (kind, noun) in [
            (MediaKind::Show, "season"),
            (MediaKind::Anime, "episode"),
            (MediaKind::Album, "track"),
        ] {
            let mut m = MediaItem::new(MediaId::new("a", "b"), kind, "x");
            m.child_count = Some(1);
            assert_eq!(m.meta_line(), format!("1 {noun}"));
            m.child_count = Some(2);
            assert_eq!(m.meta_line(), format!("2 {noun}s"));
        }
    }
    use super::*;

    fn img(kind: ImageKind, size: Option<(u32, u32)>) -> Image {
        Image {
            kind,
            url: None,
            blurhash: None,
            accent: None,
            seed: 1,
            size,
        }
    }

    fn item(art: Vec<Image>) -> MediaItem {
        let mut m = MediaItem::new(MediaId::new("a", "b"), MediaKind::Movie, "x");
        m.artwork = art;
        m
    }

    const WIDE: f32 = 16.0 / 9.0;
    const TALL: f32 = 2.0 / 3.0;

    #[test]
    fn chooser_picks_the_image_closest_to_the_tile_aspect() {
        let poster = img(ImageKind::Poster, Some((1000, 1500)));
        let thumb = img(ImageKind::Thumb, Some((1280, 720)));
        let b1 = img(ImageKind::Backdrop, Some((1920, 1080)));
        let b2 = img(ImageKind::Backdrop, Some((3840, 2160)));
        let b3 = img(ImageKind::Backdrop, Some((1500, 1500)));
        let unknown_poster = img(ImageKind::Poster, None);
        let unknown_thumb = img(ImageKind::Thumb, None);
        let logo = img(ImageKind::Logo, Some((800, 200)));
        type Want = Option<(ImageKind, Option<(u32, u32)>)>;
        let table: Vec<(&str, Vec<Image>, f32, Want)> = vec![
            (
                "poster only wide",
                vec![poster.clone()],
                WIDE,
                Some((ImageKind::Poster, poster.size)),
            ),
            (
                "poster only tall",
                vec![poster.clone()],
                TALL,
                Some((ImageKind::Poster, poster.size)),
            ),
            (
                "poster and thumb wide",
                vec![poster.clone(), thumb.clone()],
                WIDE,
                Some((ImageKind::Thumb, thumb.size)),
            ),
            (
                "poster and thumb tall",
                vec![thumb.clone(), poster.clone()],
                TALL,
                Some((ImageKind::Poster, poster.size)),
            ),
            (
                "several backdrops wide takes the largest",
                vec![poster.clone(), b1.clone(), b2.clone()],
                WIDE,
                Some((ImageKind::Backdrop, b2.size)),
            ),
            (
                "square backdrop loses to poster for tall",
                vec![b3.clone(), poster.clone()],
                TALL,
                Some((ImageKind::Poster, poster.size)),
            ),
            (
                "square backdrop beats poster for square",
                vec![poster.clone(), b3.clone()],
                1.0,
                Some((ImageKind::Backdrop, b3.size)),
            ),
            (
                "unknown aspects use the kind default wide",
                vec![unknown_poster.clone(), unknown_thumb.clone()],
                WIDE,
                Some((ImageKind::Thumb, None)),
            ),
            (
                "unknown aspects use the kind default tall",
                vec![unknown_thumb.clone(), unknown_poster.clone()],
                TALL,
                Some((ImageKind::Poster, None)),
            ),
            ("logo never wins", vec![logo.clone()], WIDE, None),
            ("none", vec![], TALL, None),
        ];
        for (name, art, tile, want) in table {
            let m = item(art);
            let got = m.pick_image(tile).map(|i| (i.kind, i.size));
            assert_eq!(got, want, "{name}");
        }
    }

    #[test]
    fn crop_is_needed_only_beyond_the_tolerance() {
        let near = img(ImageKind::Thumb, Some((1600, 900)));
        assert!(!near.needs_crop(WIDE));
        assert!(!near.needs_crop(1.9));
        let poster = img(ImageKind::Poster, Some((1000, 1500)));
        assert!(poster.needs_crop(WIDE));
        assert!(!poster.needs_crop(0.7));
    }

    #[test]
    fn media_id_round_trips() {
        let id = MediaId::new("demo", "movie-1");
        assert_eq!(MediaId::parse(&id.to_string()), Some(id));
        assert_eq!(MediaId::parse("nocolon"), None);
        assert_eq!(MediaId::parse(":x"), None);
    }

    #[test]
    fn kind_serialises_with_other() {
        let k = MediaKind::Other("podcast".into());
        let s = serde_json::to_string(&k).unwrap();
        assert_eq!(serde_json::from_str::<MediaKind>(&s).unwrap(), k);
        assert_eq!(
            serde_json::to_string(&MediaKind::Anime).unwrap(),
            "\"anime\""
        );
    }

    #[test]
    fn progress_is_clamped() {
        let mut m = MediaItem::new(MediaId::new("a", "b"), MediaKind::Movie, "x");
        m.runtime_secs = Some(100);
        m.resume_secs = Some(150);
        assert_eq!(m.progress(), Some(1.0));
    }

    #[test]
    fn sub_minute_runtimes_show_seconds_not_zero_minutes() {
        let mut m = MediaItem::new(MediaId::new("a", "b"), MediaKind::Episode, "x");
        m.runtime_secs = Some(8);
        assert_eq!(m.meta_line(), "8 s");
    }

    #[test]
    fn hdr_badges_only_real_hdr() {
        use crate::colour::{ColourInfo, VideoRange};
        let mut m = MediaItem::new(MediaId::new("a", "b"), MediaKind::Movie, "x");
        m.year = Some(2020);
        let hdr = |m: &MediaItem| m.badges().badges.first().map(|b| b.text.clone());
        m.colour = Some(ColourInfo::sdr());
        assert_eq!(hdr(&m), None);
        m.colour = Some(ColourInfo::new(VideoRange::Hdr10));
        assert_eq!(hdr(&m).as_deref(), Some("HDR10"));
        m.colour = Some(ColourInfo::new(VideoRange::Hlg));
        assert_eq!(hdr(&m).as_deref(), Some("HLG"));
        m.colour = None;
        assert_eq!(hdr(&m), None);
        assert_eq!(m.meta_line(), "2020");
    }

    #[test]
    fn a_live_item_leads_its_meta_line_with_who_is_on_and_a_film_does_not() {
        let mut m = MediaItem::new(MediaId::new("p", "1"), MediaKind::Channel, "Stream");
        m.subtitle = Some("Host. 12 watching".into());
        m.genres = vec!["music".into()];
        assert_eq!(m.meta_line(), "music");
        m.live = true;
        assert_eq!(m.meta_line(), "Host. 12 watching   music");
    }

    #[test]
    fn badges_say_how_dolby_vision_plays() {
        use crate::colour::{ColourInfo, VideoRange};
        use crate::dovi::DoviInfo;
        let mut m = MediaItem::new(MediaId::new("a", "b"), MediaKind::Movie, "x");
        m.year = Some(2020);
        let cases = [
            (
                8,
                1,
                VideoRange::DolbyVisionHdr10,
                "Dolby Vision (plays as HDR10)",
            ),
            (
                5,
                0,
                VideoRange::DolbyVision,
                "Dolby Vision (mapped by tvbench)",
            ),
            (
                7,
                6,
                VideoRange::DolbyVisionHdr10,
                "Dolby Vision (plays as HDR10)",
            ),
        ];
        for (p, c, range, text) in cases {
            let info = DoviInfo::from_jellyfin(Some(p), Some(6), Some(c)).unwrap();
            m.colour = Some(ColourInfo::with_dovi(info, range));
            assert_eq!(m.badges().badges[0].text, text);
        }
    }

    #[test]
    fn meta_line_formats_runtime() {
        let mut m = MediaItem::new(MediaId::new("a", "b"), MediaKind::Movie, "x");
        m.year = Some(2020);
        m.runtime_secs = Some(95 * 60);
        assert_eq!(m.meta_line(), "2020   1 h 35 min");
    }
}
