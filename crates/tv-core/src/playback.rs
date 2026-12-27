use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::media::{MediaId, Stream};
use crate::provider::{Ctx, ProviderResult};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioTrackInfo {
    pub id: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub channels: Option<u32>,
    pub default: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubtitleTrackInfo {
    pub id: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub default: bool,
    pub forced: bool,
    pub sdh: bool,
    pub external: bool,
    pub text_based: bool,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackList {
    pub audio: Vec<AudioTrackInfo>,
    pub subtitles: Vec<SubtitleTrackInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChapterInfo {
    pub title: String,
    pub start_secs: u32,
    pub image_url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayMethod {
    DirectPlay,
    DirectStream,
    Transcode,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StreamInfo {
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub bitrate: Option<u64>,
    pub method: PlayMethod,
    pub reason: Option<String>,
    pub colour: Option<crate::colour::ColourInfo>,
    #[serde(default)]
    pub video_profile: Option<String>,
    #[serde(default)]
    pub video_level: Option<f32>,
    #[serde(default)]
    pub frame_rate: Option<f32>,
    #[serde(default)]
    pub bit_depth: Option<u8>,
}

impl StreamInfo {
    pub fn describe_target(&mut self, target: &crate::outlook::TranscodeTarget) {
        self.video_codec = Some(target.codec.clone());
        self.width = Some(target.width);
        self.height = Some(target.height);
        self.video_profile = None;
        self.video_level = None;
        self.bit_depth = Some(8);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayReport {
    pub method: Option<PlayMethod>,
    pub video_direct: Option<bool>,
    pub audio_direct: Option<bool>,
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub bitrate: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub audio_channels: Option<u32>,
    pub hardware: Option<String>,
    pub reasons: Vec<String>,
}

impl PlayReport {
    pub fn unknown() -> PlayReport {
        PlayReport::default()
    }

    pub fn direct_play() -> PlayReport {
        PlayReport {
            method: Some(PlayMethod::DirectPlay),
            ..PlayReport::default()
        }
    }
}

pub fn reason_codes(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn reason_words(code: &str) -> String {
    match code {
        "ContainerBitrateExceedsLimit" => return "bitrate is above the quality limit".into(),
        "DirectPlayError" => return "direct play failed on this box".into(),
        "UnknownVideoStreamInfo" => return "the video stream could not be read".into(),
        "UnknownAudioStreamInfo" => return "the audio stream could not be read".into(),
        _ => {}
    }
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in code.chars() {
        if c.is_uppercase() && !word.is_empty() {
            words.push(word.to_lowercase());
            word.clear();
        }
        word.push(c);
    }
    if !word.is_empty() {
        words.push(word.to_lowercase());
    }
    let mut text = words.join(" ");
    if text.ends_with("not supported") {
        text.push_str(" by this box");
    }
    if text.is_empty() {
        "unknown reason".into()
    } else {
        text
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QualityOption {
    pub id: String,
    pub label: String,
    pub max_bitrate: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub direct: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QualityOptions {
    pub options: Vec<QualityOption>,
    pub current: StreamInfo,
    pub selected: String,
    #[serde(default)]
    pub can_transcode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    Intro,
    Credits,
    Recap,
    Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub kind: SegmentKind,
    pub start_secs: f64,
    pub end_secs: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trickplay {
    pub sheet_urls: Vec<String>,
    pub interval_ms: u32,
    pub tile_columns: u32,
    pub tile_rows: u32,
    pub thumb_width: u32,
    pub thumb_height: u32,
    pub thumbnail_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThumbSlot {
    pub sheet: usize,
    pub column: u32,
    pub row: u32,
}

impl Trickplay {
    pub fn slot_at(&self, secs: f64) -> Option<ThumbSlot> {
        if self.interval_ms == 0 || self.thumbnail_count == 0 || secs < 0.0 {
            return None;
        }
        let per_sheet = self.tile_columns.checked_mul(self.tile_rows)?.max(1);
        let index = ((secs * 1000.0) / self.interval_ms as f64) as u32;
        let index = index.min(self.thumbnail_count - 1);
        let within = index % per_sheet;
        Some(ThumbSlot {
            sheet: (index / per_sheet) as usize,
            column: within % self.tile_columns.max(1),
            row: within / self.tile_columns.max(1),
        })
    }
}

impl Trickplay {
    pub fn tile_uv(&self, secs: f64, sheet_w: u32, sheet_h: u32) -> Option<(usize, [f32; 4])> {
        let slot = self.slot_at(secs)?;
        if sheet_w == 0 || sheet_h == 0 {
            return None;
        }
        let tile_w = self.thumb_width as f32 / sheet_w as f32;
        let tile_h = self.thumb_height as f32 / sheet_h as f32;
        let x = slot.column as f32 * tile_w;
        let y = slot.row as f32 * tile_h;
        Some((slot.sheet, [x, y, x + tile_w, y + tile_h]))
    }

    pub fn aspect(&self) -> f32 {
        if self.thumb_height == 0 {
            1.0
        } else {
            self.thumb_width as f32 / self.thumb_height as f32
        }
    }
}

pub fn segment_at(segments: &[Segment], kind: SegmentKind, position_secs: f64) -> Option<Segment> {
    segments
        .iter()
        .copied()
        .find(|s| s.kind == kind && position_secs >= s.start_secs && position_secs < s.end_secs)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    pub position_secs: f64,
    pub paused: bool,
}

#[async_trait]
pub trait Tracks: Send + Sync {
    async fn tracks(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<TrackList>;
}

#[async_trait]
pub trait Chapters: Send + Sync {
    async fn chapters(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<ChapterInfo>>;
}

#[async_trait]
pub trait Quality: Send + Sync {
    async fn quality(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<QualityOptions>;
    async fn stream_with(
        &self,
        ctx: &Ctx,
        id: &MediaId,
        option: &str,
        start_secs: u32,
    ) -> ProviderResult<(Stream, StreamInfo)>;
}

#[async_trait]
pub trait Segments: Send + Sync {
    async fn segments(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Segment>>;
}

#[async_trait]
pub trait TrickplayCap: Send + Sync {
    async fn trickplay(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Option<Trickplay>>;
}

#[async_trait]
pub trait PlaySession: Send + Sync {
    async fn started(&self, ctx: &Ctx, id: &MediaId, state: SessionState) -> ProviderResult<()>;
    async fn progressed(&self, ctx: &Ctx, id: &MediaId, state: SessionState) -> ProviderResult<()>;
    async fn stopped(&self, ctx: &Ctx, id: &MediaId, state: SessionState) -> ProviderResult<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> Trickplay {
        Trickplay {
            sheet_urls: vec!["a".into(), "b".into()],
            interval_ms: 10_000,
            tile_columns: 3,
            tile_rows: 2,
            thumb_width: 320,
            thumb_height: 180,
            thumbnail_count: 8,
        }
    }

    #[test]
    fn reason_codes_read_as_plain_words() {
        assert_eq!(
            reason_words("AudioCodecNotSupported"),
            "audio codec not supported by this box"
        );
        assert_eq!(
            reason_words("ContainerBitrateExceedsLimit"),
            "bitrate is above the quality limit"
        );
        assert_eq!(
            reason_words("SubtitleCodecNotSupported"),
            "subtitle codec not supported by this box"
        );
        assert_eq!(
            reason_codes("A, B,,C"),
            ["A".to_string(), "B".into(), "C".into()]
        );
    }

    #[test]
    fn trickplay_slot_walks_tiles_then_sheets() {
        let t = sheet();
        assert_eq!(
            t.slot_at(0.0),
            Some(ThumbSlot {
                sheet: 0,
                column: 0,
                row: 0
            })
        );
        assert_eq!(
            t.slot_at(25.0),
            Some(ThumbSlot {
                sheet: 0,
                column: 2,
                row: 0
            })
        );
        assert_eq!(
            t.slot_at(35.0),
            Some(ThumbSlot {
                sheet: 0,
                column: 0,
                row: 1
            })
        );
        assert_eq!(
            t.slot_at(65.0),
            Some(ThumbSlot {
                sheet: 1,
                column: 0,
                row: 0
            })
        );
    }

    #[test]
    fn tile_uv_crops_the_right_cell_of_the_sheet() {
        let t = sheet();
        let (s, uv) = t.tile_uv(35.0, 960, 360).unwrap();
        assert_eq!(s, 0);
        assert!((uv[0] - 0.0).abs() < 1e-6 && (uv[1] - 0.5).abs() < 1e-6);
        assert!((uv[2] - 1.0 / 3.0).abs() < 1e-6 && (uv[3] - 1.0).abs() < 1e-6);
        let (s, uv) = t.tile_uv(25.0, 960, 360).unwrap();
        assert_eq!(s, 0);
        assert!((uv[0] - 2.0 / 3.0).abs() < 1e-6 && uv[1] == 0.0);
        assert_eq!(t.tile_uv(65.0, 960, 360).unwrap().0, 1);
        assert!(t.tile_uv(1.0, 0, 0).is_none());
    }

    #[test]
    fn trickplay_slot_clamps_to_the_last_thumbnail_and_rejects_bad_input() {
        let t = sheet();
        assert_eq!(
            t.slot_at(9999.0),
            Some(ThumbSlot {
                sheet: 1,
                column: 1,
                row: 0
            })
        );
        assert_eq!(t.slot_at(-1.0), None);
        let mut zero = sheet();
        zero.interval_ms = 0;
        assert_eq!(zero.slot_at(1.0), None);
    }

    #[test]
    fn segment_lookup_is_half_open_and_per_kind() {
        let s = [
            Segment {
                kind: SegmentKind::Intro,
                start_secs: 10.0,
                end_secs: 40.0,
            },
            Segment {
                kind: SegmentKind::Credits,
                start_secs: 100.0,
                end_secs: 120.0,
            },
        ];
        assert!(segment_at(&s, SegmentKind::Intro, 10.0).is_some());
        assert!(segment_at(&s, SegmentKind::Intro, 40.0).is_none());
        assert!(segment_at(&s, SegmentKind::Credits, 20.0).is_none());
        assert!(segment_at(&s, SegmentKind::Credits, 119.9).is_some());
    }
}
