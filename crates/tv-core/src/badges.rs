use serde::{Deserialize, Serialize};

use crate::colour::ColourInfo;

pub const MAX_BADGES: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoInfo {
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub codec: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioInfo {
    #[serde(default)]
    pub codec: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub channels: Option<u32>,
    #[serde(default)]
    pub layout: Option<String>,
    #[serde(default)]
    pub spatial: Option<String>,
    #[serde(default)]
    pub default: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleInfo {
    #[serde(default)]
    pub codec: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub hearing_impaired: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaInfo {
    #[serde(default)]
    pub video: Option<VideoInfo>,
    #[serde(default)]
    pub audio: Vec<AudioInfo>,
    #[serde(default)]
    pub subtitles: Vec<SubtitleInfo>,
}

impl MediaInfo {
    pub fn is_empty(&self) -> bool {
        self.video.is_none() && self.audio.is_empty() && self.subtitles.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeKind {
    Resolution,
    Hdr,
    Audio,
    VideoCodec,
    Subtitles,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Badge {
    pub kind: BadgeKind,
    pub text: String,
    pub label: String,
}

impl Badge {
    pub fn short(&self) -> &str {
        if self.kind == BadgeKind::Hdr && self.text.starts_with("Dolby Vision") {
            "Dolby Vision"
        } else {
            &self.text
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Sd,
    P720,
    P1080,
    K4,
    K8,
}

impl Resolution {
    pub fn from_size(width: Option<u32>, height: Option<u32>) -> Option<Resolution> {
        let (w, h) = (width.unwrap_or(0), height.unwrap_or(0));
        if w == 0 && h == 0 {
            return None;
        }
        Some(if w >= 7000 || h >= 4000 {
            Resolution::K8
        } else if w >= 3200 || h >= 2000 {
            Resolution::K4
        } else if w >= 1800 || h >= 1000 {
            Resolution::P1080
        } else if w >= 1200 || h >= 700 {
            Resolution::P720
        } else {
            Resolution::Sd
        })
    }

    pub fn text(self) -> &'static str {
        match self {
            Resolution::Sd => "SD",
            Resolution::P720 => "720p",
            Resolution::P1080 => "1080p",
            Resolution::K4 => "4K",
            Resolution::K8 => "8K",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFamily {
    DolbyAtmos,
    DtsX,
    TrueHd,
    DtsHdMa,
    DtsHd,
    DolbyDigitalPlus,
    DolbyDigital,
    Dts,
    Flac,
    Aac,
    Opus,
}

impl AudioFamily {
    pub fn text(self) -> &'static str {
        match self {
            AudioFamily::DolbyAtmos => "Dolby Atmos",
            AudioFamily::DtsX => "DTS:X",
            AudioFamily::TrueHd => "TrueHD",
            AudioFamily::DtsHdMa => "DTS-HD MA",
            AudioFamily::DtsHd => "DTS-HD",
            AudioFamily::DolbyDigitalPlus => "Dolby Digital Plus",
            AudioFamily::DolbyDigital => "Dolby Digital",
            AudioFamily::Dts => "DTS",
            AudioFamily::Flac => "FLAC",
            AudioFamily::Aac => "AAC",
            AudioFamily::Opus => "Opus",
        }
    }

    fn rank(self) -> u8 {
        match self {
            AudioFamily::DolbyAtmos | AudioFamily::DtsX => 10,
            AudioFamily::TrueHd => 9,
            AudioFamily::DtsHdMa => 8,
            AudioFamily::DtsHd => 7,
            AudioFamily::DolbyDigitalPlus => 6,
            AudioFamily::Dts => 5,
            AudioFamily::DolbyDigital => 4,
            AudioFamily::Flac => 3,
            AudioFamily::Aac => 2,
            AudioFamily::Opus => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecBase {
    TrueHd,
    Eac3,
    Ac3,
    Dts,
    Flac,
    Aac,
    Opus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bitstream {
    Ac3,
    Eac3,
    Dts,
    DtsHd,
    TrueHd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioChoice {
    pub family: AudioFamily,
    pub base: CodecBase,
    pub channels: Option<u32>,
}

fn squeeze(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

fn codec_base(codec: &str) -> Option<CodecBase> {
    let s = squeeze(codec);
    if s.contains("truehd") || s == "mlp" {
        Some(CodecBase::TrueHd)
    } else if s.contains("eac3") || s.contains("ddp") {
        Some(CodecBase::Eac3)
    } else if s.contains("ac3") {
        Some(CodecBase::Ac3)
    } else if s.starts_with("dts") || s == "dca" {
        Some(CodecBase::Dts)
    } else if s.contains("flac") {
        Some(CodecBase::Flac)
    } else if s.contains("aac") {
        Some(CodecBase::Aac)
    } else if s.contains("opus") {
        Some(CodecBase::Opus)
    } else {
        None
    }
}

fn mentions_atmos(text: &str) -> bool {
    squeeze(text).contains("atmos")
}

fn mentions_dtsx(text: &str) -> bool {
    let s = squeeze(text);
    s.contains("dtsx")
}

impl AudioInfo {
    pub fn choice(&self) -> Option<AudioChoice> {
        let base = codec_base(self.codec.as_deref()?)?;
        let own_text = [self.profile.as_deref(), self.title.as_deref()];
        let spatial = self.spatial.as_deref().map(squeeze).unwrap_or_default();
        let atmos = spatial == "dolbyatmos" || own_text.iter().flatten().any(|t| mentions_atmos(t));
        let dtsx = spatial == "dtsx" || own_text.iter().flatten().any(|t| mentions_dtsx(t));
        let family = if atmos && matches!(base, CodecBase::TrueHd | CodecBase::Eac3) {
            AudioFamily::DolbyAtmos
        } else if dtsx && base == CodecBase::Dts {
            AudioFamily::DtsX
        } else {
            match base {
                CodecBase::TrueHd => AudioFamily::TrueHd,
                CodecBase::Eac3 => AudioFamily::DolbyDigitalPlus,
                CodecBase::Ac3 => AudioFamily::DolbyDigital,
                CodecBase::Dts => {
                    let p = self.profile.as_deref().map(squeeze).unwrap_or_default();
                    if p.contains("dtshdma") || p.contains("dtshdmasterai") {
                        AudioFamily::DtsHdMa
                    } else if p.contains("dtshd") {
                        AudioFamily::DtsHd
                    } else {
                        AudioFamily::Dts
                    }
                }
                CodecBase::Flac => AudioFamily::Flac,
                CodecBase::Aac => AudioFamily::Aac,
                CodecBase::Opus => AudioFamily::Opus,
            }
        };
        Some(AudioChoice {
            family,
            base,
            channels: self.channel_count(),
        })
    }

    fn channel_count(&self) -> Option<u32> {
        if let Some(c) = self.channels.filter(|c| *c > 0) {
            return Some(c);
        }
        let l = self.layout.as_deref()?.to_lowercase();
        if l.starts_with("7.1") {
            Some(8)
        } else if l.starts_with("5.1") {
            Some(6)
        } else if l.starts_with("stereo") || l.starts_with("2.0") {
            Some(2)
        } else if l.starts_with("mono") {
            Some(1)
        } else {
            None
        }
    }
}

pub fn channel_layout_text(channels: u32) -> Option<&'static str> {
    Some(match channels {
        1 => "1.0",
        2 => "2.0",
        3 => "2.1",
        4 => "4.0",
        5 => "5.0",
        6 => "5.1",
        7 => "6.1",
        8 => "7.1",
        _ => return None,
    })
}

impl AudioChoice {
    pub fn bitstream(&self) -> Option<Bitstream> {
        match self.base {
            CodecBase::TrueHd => Some(Bitstream::TrueHd),
            CodecBase::Eac3 => Some(Bitstream::Eac3),
            CodecBase::Ac3 => Some(Bitstream::Ac3),
            CodecBase::Dts => Some(match self.family {
                AudioFamily::DtsHdMa | AudioFamily::DtsHd | AudioFamily::DtsX => Bitstream::DtsHd,
                _ => Bitstream::Dts,
            }),
            _ => None,
        }
    }

    pub fn is_spatial(&self) -> bool {
        matches!(self.family, AudioFamily::DolbyAtmos | AudioFamily::DtsX)
    }

    pub fn output_note(&self, max_channels: u32, takes: &[Bitstream]) -> Option<String> {
        if self.bitstream().is_some_and(|b| takes.contains(&b)) {
            return None;
        }
        let source = self.channels?;
        let out = source.min(max_channels.max(1));
        if !self.is_spatial() && out >= source {
            return None;
        }
        let layout = channel_layout_text(out)?;
        Some(format!("plays as {layout} on this box"))
    }

    pub fn text(&self) -> String {
        match self.channels.and_then(channel_layout_text) {
            Some(l) => format!("{} {l}", self.family.text()),
            None => self.family.text().to_string(),
        }
    }
}

fn best_audio(audio: &[AudioInfo]) -> Option<AudioChoice> {
    audio
        .iter()
        .filter_map(|a| a.choice().map(|c| (c, a.default)))
        .max_by_key(|(c, default)| {
            (
                c.family.rank(),
                c.channels.unwrap_or(0).min(8),
                *default as u8,
            )
        })
        .map(|(c, _)| c)
}

fn video_codec_text(codec: &str) -> Option<&'static str> {
    let s = squeeze(codec);
    match s.as_str() {
        "hevc" | "h265" => Some("HEVC"),
        "h264" | "avc" => Some("H.264"),
        "av1" => Some("AV1"),
        _ => None,
    }
}

fn subtitle_text(s: &SubtitleInfo) -> Option<&'static str> {
    let codec = s.codec.as_deref().map(squeeze).unwrap_or_default();
    let title = s.title.as_deref().map(squeeze).unwrap_or_default();
    if s.hearing_impaired || title.contains("sdh") {
        Some("SDH")
    } else if codec.contains("eia608")
        || codec.contains("eia708")
        || codec == "ccdec"
        || title.contains("closedcaption")
    {
        Some("CC")
    } else {
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaBadges {
    pub badges: Vec<Badge>,
    pub best_audio: Option<AudioChoice>,
}

impl MediaBadges {
    pub fn new(info: &MediaInfo, colour: Option<&ColourInfo>) -> MediaBadges {
        let mut badges = Vec::new();
        let video = info.video.as_ref();
        if let Some(r) = video.and_then(|v| Resolution::from_size(v.width, v.height)) {
            badges.push(Badge {
                kind: BadgeKind::Resolution,
                text: r.text().into(),
                label: format!("{} resolution", r.text()),
            });
        }
        if let Some(t) = colour.and_then(|c| c.badge()) {
            badges.push(Badge {
                kind: BadgeKind::Hdr,
                text: t.into(),
                label: t.into(),
            });
        }
        let best = best_audio(&info.audio);
        if let Some(c) = best {
            let text = c.text();
            badges.push(Badge {
                kind: BadgeKind::Audio,
                label: text.clone(),
                text,
            });
        }
        if let Some(t) = video
            .and_then(|v| v.codec.as_deref())
            .and_then(video_codec_text)
        {
            badges.push(Badge {
                kind: BadgeKind::VideoCodec,
                text: t.into(),
                label: format!("{t} video"),
            });
        }
        if let Some(t) = info.subtitles.iter().filter_map(subtitle_text).min() {
            badges.push(Badge {
                kind: BadgeKind::Subtitles,
                text: t.into(),
                label: match t {
                    "SDH" => "Subtitles for the deaf and hard of hearing".into(),
                    _ => "Closed captions".into(),
                },
            });
        }
        MediaBadges {
            badges,
            best_audio: best,
        }
    }

    pub fn shown(&self, max: usize) -> &[Badge] {
        &self.badges[..self.badges.len().min(max.min(MAX_BADGES))]
    }

    pub fn tile(&self) -> Vec<&Badge> {
        self.badges
            .iter()
            .filter(|b| matches!(b.kind, BadgeKind::Resolution | BadgeKind::Hdr))
            .collect()
    }

    pub fn audio(&self) -> Option<&Badge> {
        self.badges.iter().find(|b| b.kind == BadgeKind::Audio)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::VideoRange;
    use crate::dovi::DoviInfo;

    fn video(w: u32, h: u32, codec: &str) -> VideoInfo {
        VideoInfo {
            width: Some(w),
            height: Some(h),
            codec: Some(codec.into()),
        }
    }

    fn audio(codec: &str, channels: u32) -> AudioInfo {
        AudioInfo {
            codec: Some(codec.into()),
            channels: Some(channels),
            ..AudioInfo::default()
        }
    }

    fn texts(b: &MediaBadges) -> Vec<&str> {
        b.badges.iter().map(|b| b.text.as_str()).collect()
    }

    #[test]
    fn a_4k_hdr10_truehd_atmos_item_shows_resolution_hdr_audio_codec() {
        let mut a = audio("truehd", 8);
        a.spatial = Some("DolbyAtmos".into());
        let info = MediaInfo {
            video: Some(video(3840, 2160, "hevc")),
            audio: vec![a],
            subtitles: vec![],
        };
        let c = ColourInfo::new(VideoRange::Hdr10);
        let b = MediaBadges::new(&info, Some(&c));
        assert_eq!(texts(&b), ["4K", "HDR10", "Dolby Atmos 7.1", "HEVC"]);
        assert_eq!(b.audio().unwrap().label, "Dolby Atmos 7.1");
    }

    #[test]
    fn a_1080p_sdr_aac_stereo_item_shows_no_hdr() {
        let info = MediaInfo {
            video: Some(video(1920, 1080, "h264")),
            audio: vec![audio("aac", 2)],
            subtitles: vec![],
        };
        let b = MediaBadges::new(&info, Some(&ColourInfo::sdr()));
        assert_eq!(texts(&b), ["1080p", "AAC 2.0", "H.264"]);
    }

    #[test]
    fn dolby_vision_profile_5_with_eac3_5_1_names_its_path() {
        let info = MediaInfo {
            video: Some(video(3840, 2160, "hevc")),
            audio: vec![audio("eac3", 6)],
            subtitles: vec![],
        };
        let dovi = DoviInfo::from_jellyfin(Some(5), Some(6), Some(0)).unwrap();
        let c = ColourInfo::with_dovi(dovi, VideoRange::DolbyVision);
        let b = MediaBadges::new(&info, Some(&c));
        assert_eq!(
            texts(&b),
            [
                "4K",
                "Dolby Vision (mapped by tvbench)",
                "Dolby Digital Plus 5.1",
                "HEVC"
            ]
        );
    }

    #[test]
    fn unknown_fields_make_no_badges_and_no_invented_hd() {
        let b = MediaBadges::new(&MediaInfo::default(), None);
        assert!(b.badges.is_empty());
        let info = MediaInfo {
            video: Some(VideoInfo::default()),
            audio: vec![AudioInfo::default()],
            subtitles: vec![SubtitleInfo::default()],
        };
        assert!(MediaBadges::new(&info, None).badges.is_empty());
    }

    #[test]
    fn a_truehd_track_without_the_spatial_flag_is_not_atmos() {
        let info = MediaInfo {
            video: None,
            audio: vec![audio("truehd", 8)],
            subtitles: vec![],
        };
        let b = MediaBadges::new(&info, None);
        assert_eq!(texts(&b), ["TrueHD 7.1"]);
    }

    #[test]
    fn atmos_is_read_from_the_stream_profile_or_title_when_the_flag_is_absent() {
        let mut a = audio("truehd", 8);
        a.profile = Some("Dolby TrueHD + Dolby Atmos".into());
        assert_eq!(a.choice().unwrap().family, AudioFamily::DolbyAtmos);
        let mut b = audio("eac3", 6);
        b.title = Some("English - Dolby Digital+ Atmos - 5.1".into());
        assert_eq!(b.choice().unwrap().family, AudioFamily::DolbyAtmos);
        let mut c = audio("eac3", 6);
        c.title = Some("English - Dolby Digital+ - 5.1".into());
        assert_eq!(c.choice().unwrap().family, AudioFamily::DolbyDigitalPlus);
    }

    #[test]
    fn atmos_is_not_claimed_on_a_codec_that_cannot_carry_it() {
        let mut a = audio("aac", 2);
        a.title = Some("Atmos remix".into());
        assert_eq!(a.choice().unwrap().family, AudioFamily::Aac);
        let mut d = audio("dts", 6);
        d.title = Some("Dolby Atmos".into());
        assert_eq!(d.choice().unwrap().family, AudioFamily::Dts);
    }

    #[test]
    fn dts_x_comes_from_the_flag_or_the_profile_only() {
        let mut a = audio("dts", 8);
        a.spatial = Some("DTSX".into());
        assert_eq!(a.choice().unwrap().family, AudioFamily::DtsX);
        assert_eq!(a.choice().unwrap().text(), "DTS:X 7.1");
        let mut p = audio("dts", 8);
        p.profile = Some("DTS-HD MA + DTS:X".into());
        assert_eq!(p.choice().unwrap().family, AudioFamily::DtsX);
        let mut ma = audio("dts", 8);
        ma.profile = Some("DTS-HD MA".into());
        assert_eq!(ma.choice().unwrap().family, AudioFamily::DtsHdMa);
        assert_eq!(audio("dts", 6).choice().unwrap().family, AudioFamily::Dts);
    }

    #[test]
    fn the_best_audio_track_wins_over_a_default_commentary() {
        let mut commentary = audio("aac", 2);
        commentary.default = true;
        let info = MediaInfo {
            video: None,
            audio: vec![commentary, audio("ac3", 6), audio("truehd", 8)],
            subtitles: vec![],
        };
        assert_eq!(texts(&MediaBadges::new(&info, None)), ["TrueHD 7.1"]);
    }

    #[test]
    fn resolution_comes_from_the_real_frame_size() {
        use Resolution::*;
        let cases = [
            (7680, 4320, K8),
            (8192, 3456, K8),
            (3840, 2160, K4),
            (4096, 1716, K4),
            (3840, 1600, K4),
            (1920, 1080, P1080),
            (1920, 800, P1080),
            (1440, 1080, P1080),
            (1280, 720, P720),
            (1280, 544, P720),
            (720, 480, Sd),
            (1024, 576, Sd),
        ];
        for (w, h, want) in cases {
            assert_eq!(
                Resolution::from_size(Some(w), Some(h)),
                Some(want),
                "{w}x{h}"
            );
        }
        assert_eq!(Resolution::from_size(None, None), None);
        assert_eq!(Resolution::from_size(Some(0), Some(0)), None);
    }

    #[test]
    fn an_8k_source_says_8k() {
        let info = MediaInfo {
            video: Some(video(7680, 4320, "av1")),
            audio: vec![],
            subtitles: vec![],
        };
        assert_eq!(texts(&MediaBadges::new(&info, None)), ["8K", "AV1"]);
    }

    #[test]
    fn at_most_four_badges_drop_the_lowest_priority_first() {
        let mut a = audio("truehd", 8);
        a.spatial = Some("DolbyAtmos".into());
        let info = MediaInfo {
            video: Some(video(3840, 2160, "hevc")),
            audio: vec![a],
            subtitles: vec![SubtitleInfo {
                hearing_impaired: true,
                ..SubtitleInfo::default()
            }],
        };
        let c = ColourInfo::new(VideoRange::Hlg);
        let b = MediaBadges::new(&info, Some(&c));
        assert_eq!(b.badges.len(), 5);
        assert_eq!(
            b.shown(4).iter().map(|b| b.kind).collect::<Vec<_>>(),
            [
                BadgeKind::Resolution,
                BadgeKind::Hdr,
                BadgeKind::Audio,
                BadgeKind::VideoCodec
            ]
        );
        assert_eq!(b.shown(2).len(), 2);
        assert_eq!(b.shown(9).len(), MAX_BADGES);
        assert_eq!(
            b.tile().iter().map(|b| b.short()).collect::<Vec<_>>(),
            ["4K", "HLG"]
        );
    }

    #[test]
    fn subtitle_badges_need_a_real_marker() {
        let plain = SubtitleInfo {
            codec: Some("subrip".into()),
            title: Some("English".into()),
            hearing_impaired: false,
        };
        let sdh = SubtitleInfo {
            title: Some("English SDH".into()),
            ..plain.clone()
        };
        let cc = SubtitleInfo {
            codec: Some("eia_608".into()),
            ..plain.clone()
        };
        assert_eq!(subtitle_text(&plain), None);
        assert_eq!(subtitle_text(&sdh), Some("SDH"));
        assert_eq!(subtitle_text(&cc), Some("CC"));
    }

    #[test]
    fn the_note_tells_what_the_box_plays_when_it_is_lesser_than_the_source() {
        let mut a = audio("truehd", 8);
        a.spatial = Some("DolbyAtmos".into());
        let c = a.choice().unwrap();
        assert_eq!(
            c.output_note(6, &[]).as_deref(),
            Some("plays as 5.1 on this box")
        );
        assert_eq!(
            c.output_note(2, &[Bitstream::Eac3]).as_deref(),
            Some("plays as 2.0 on this box")
        );
        assert_eq!(
            c.output_note(8, &[]).as_deref(),
            Some("plays as 7.1 on this box")
        );
        assert_eq!(c.output_note(2, &[Bitstream::TrueHd]), None);
        let plain = audio("truehd", 8).choice().unwrap();
        assert_eq!(plain.output_note(8, &[]), None);
        assert_eq!(
            plain.output_note(2, &[]).as_deref(),
            Some("plays as 2.0 on this box")
        );
        assert_eq!(audio("aac", 2).choice().unwrap().output_note(2, &[]), None);
        assert_eq!(
            audio("aac", 2)
                .choice()
                .unwrap()
                .output_note(1, &[])
                .as_deref(),
            Some("plays as 1.0 on this box")
        );
    }

    #[test]
    fn channels_fall_back_to_the_layout_text() {
        let a = AudioInfo {
            codec: Some("ac3".into()),
            layout: Some("5.1(side)".into()),
            ..AudioInfo::default()
        };
        assert_eq!(a.choice().unwrap().text(), "Dolby Digital 5.1");
        let m = AudioInfo {
            codec: Some("aac".into()),
            layout: Some("stereo".into()),
            ..AudioInfo::default()
        };
        assert_eq!(m.choice().unwrap().text(), "AAC 2.0");
    }
}
