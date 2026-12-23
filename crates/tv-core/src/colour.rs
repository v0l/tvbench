use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoRange {
    Sdr,
    Hdr10,
    Hdr10Plus,
    Hlg,
    DolbyVision,
    DolbyVisionHdr10,
    DolbyVisionHlg,
    DolbyVisionSdr,
}

use glass_bench_core::Transfer;

impl VideoRange {
    pub const ALL: [VideoRange; 8] = [
        VideoRange::Sdr,
        VideoRange::Hdr10,
        VideoRange::Hdr10Plus,
        VideoRange::Hlg,
        VideoRange::DolbyVision,
        VideoRange::DolbyVisionHdr10,
        VideoRange::DolbyVisionHlg,
        VideoRange::DolbyVisionSdr,
    ];

    pub fn from_jellyfin(value: &str) -> Option<VideoRange> {
        Some(match value {
            "SDR" => VideoRange::Sdr,
            "HDR10" => VideoRange::Hdr10,
            "HDR10Plus" => VideoRange::Hdr10Plus,
            "HLG" => VideoRange::Hlg,
            "DOVI" | "DOVIWithEL" | "DOVIInvalid" => VideoRange::DolbyVision,
            "DOVIWithHDR10" | "DOVIWithHDR10Plus" | "DOVIWithELHDR10Plus" => {
                VideoRange::DolbyVisionHdr10
            }
            "DOVIWithHLG" => VideoRange::DolbyVisionHlg,
            "DOVIWithSDR" => VideoRange::DolbyVisionSdr,
            _ => return None,
        })
    }

    pub fn transfer(self) -> Option<Transfer> {
        match self {
            VideoRange::Sdr | VideoRange::DolbyVisionSdr => Some(Transfer::Sdr),
            VideoRange::Hdr10 | VideoRange::Hdr10Plus | VideoRange::DolbyVisionHdr10 => {
                Some(Transfer::Pq)
            }
            VideoRange::Hlg | VideoRange::DolbyVisionHlg => Some(Transfer::Hlg),
            VideoRange::DolbyVision => None,
        }
    }

    pub fn is_hdr(self) -> bool {
        self != VideoRange::Sdr
    }

    pub fn is_dolby_vision(self) -> bool {
        matches!(
            self,
            VideoRange::DolbyVision
                | VideoRange::DolbyVisionHdr10
                | VideoRange::DolbyVisionHlg
                | VideoRange::DolbyVisionSdr
        )
    }

    pub fn badge(self) -> Option<&'static str> {
        match self {
            VideoRange::Sdr => None,
            VideoRange::Hdr10 => Some("HDR10"),
            VideoRange::Hdr10Plus => Some("HDR10+"),
            VideoRange::Hlg => Some("HLG"),
            VideoRange::DolbyVision | VideoRange::DolbyVisionSdr => Some("Dolby Vision"),
            VideoRange::DolbyVisionHdr10 => Some("Dolby Vision, HDR10"),
            VideoRange::DolbyVisionHlg => Some("Dolby Vision, HLG"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MasteringDisplay {
    pub red: (f32, f32),
    pub green: (f32, f32),
    pub blue: (f32, f32),
    pub white: (f32, f32),
    pub max_nits: f32,
    pub min_nits: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContentLight {
    pub max_content_nits: f32,
    pub max_frame_average_nits: f32,
}

impl MasteringDisplay {
    pub fn declared(self) -> Option<MasteringDisplay> {
        (self.max_nits > 0.0 && self.max_nits > self.min_nits).then_some(self)
    }
}

impl ContentLight {
    pub fn declared(self) -> Option<ContentLight> {
        (self.max_content_nits > 0.0).then_some(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColourInfo {
    pub range: VideoRange,
    pub mastering: Option<MasteringDisplay>,
    pub light: Option<ContentLight>,
    #[serde(default)]
    pub dovi: Option<crate::dovi::DoviInfo>,
}

impl ColourInfo {
    pub fn new(range: VideoRange) -> ColourInfo {
        ColourInfo {
            range,
            mastering: None,
            light: None,
            dovi: None,
        }
    }

    pub fn with_dovi(dovi: crate::dovi::DoviInfo, fallback: VideoRange) -> ColourInfo {
        let mut c = ColourInfo::new(dovi.range().unwrap_or(fallback));
        c.dovi = Some(dovi);
        c
    }

    pub fn sdr() -> ColourInfo {
        ColourInfo::new(VideoRange::Sdr)
    }

    pub fn from_caps(
        colorimetry: Option<&str>,
        mastering: Option<&str>,
        light: Option<&str>,
    ) -> Option<ColourInfo> {
        let range = range_from_colorimetry(colorimetry?)?;
        Some(ColourInfo {
            range,
            mastering: mastering.and_then(parse_mastering_display_info),
            light: light.and_then(parse_content_light_level),
            dovi: None,
        })
    }

    pub fn badge(&self) -> Option<&'static str> {
        match self.dovi.and_then(|d| d.path()) {
            Some(path) => Some(crate::dovi::badge_for(path)),
            None => self.range.badge(),
        }
    }

    pub fn maps_with_rpu(&self) -> bool {
        self.dovi.and_then(|d| d.path()) == Some(crate::dovi::DoviPath::MapWithRpu)
    }

    pub fn output_transfer(&self) -> Option<Transfer> {
        if self.maps_with_rpu() {
            Some(Transfer::Pq)
        } else {
            self.range.transfer()
        }
    }
}

pub fn range_from_colorimetry(colorimetry: &str) -> Option<VideoRange> {
    match colorimetry.trim() {
        "bt2100-pq" => Some(VideoRange::Hdr10),
        "bt2100-hlg" => Some(VideoRange::Hlg),
        "bt709" | "bt601" | "smpte240m" | "srgb" | "bt2020" | "bt2020-10" | "bt470bg"
        | "smpte170m" => Some(VideoRange::Sdr),
        _ => None,
    }
}

pub fn parse_mastering_display_info(s: &str) -> Option<MasteringDisplay> {
    let v: Vec<u32> = s
        .split(':')
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    if v.len() != 10 {
        return None;
    }
    let c = |a: u32| a as f32 / 50_000.0;
    MasteringDisplay {
        red: (c(v[0]), c(v[1])),
        green: (c(v[2]), c(v[3])),
        blue: (c(v[4]), c(v[5])),
        white: (c(v[6]), c(v[7])),
        max_nits: v[8] as f32 / 10_000.0,
        min_nits: v[9] as f32 / 10_000.0,
    }
    .declared()
}

pub fn parse_content_light_level(s: &str) -> Option<ContentLight> {
    let (a, b) = s.split_once(':')?;
    let max_content_nits: f32 = a.trim().parse().ok()?;
    let max_frame_average_nits: f32 = b.trim().parse().ok()?;
    ContentLight {
        max_content_nits,
        max_frame_average_nits,
    }
    .declared()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_video_range_is_listed_once_in_order() {
        let place = |r: VideoRange| match r {
            VideoRange::Sdr => 0,
            VideoRange::Hdr10 => 1,
            VideoRange::Hdr10Plus => 2,
            VideoRange::Hlg => 3,
            VideoRange::DolbyVision => 4,
            VideoRange::DolbyVisionHdr10 => 5,
            VideoRange::DolbyVisionHlg => 6,
            VideoRange::DolbyVisionSdr => 7,
        };
        for (i, r) in VideoRange::ALL.into_iter().enumerate() {
            assert_eq!(place(r), i);
        }
    }

    #[test]
    fn jellyfin_range_types_map_to_what_the_source_is() {
        let cases = [
            ("SDR", VideoRange::Sdr, None, Some(Transfer::Sdr)),
            (
                "HDR10",
                VideoRange::Hdr10,
                Some("HDR10"),
                Some(Transfer::Pq),
            ),
            (
                "HDR10Plus",
                VideoRange::Hdr10Plus,
                Some("HDR10+"),
                Some(Transfer::Pq),
            ),
            ("HLG", VideoRange::Hlg, Some("HLG"), Some(Transfer::Hlg)),
            ("DOVI", VideoRange::DolbyVision, Some("Dolby Vision"), None),
            (
                "DOVIWithHDR10",
                VideoRange::DolbyVisionHdr10,
                Some("Dolby Vision, HDR10"),
                Some(Transfer::Pq),
            ),
            (
                "DOVIWithSDR",
                VideoRange::DolbyVisionSdr,
                Some("Dolby Vision"),
                Some(Transfer::Sdr),
            ),
        ];
        for (name, range, badge, transfer) in cases {
            let r = VideoRange::from_jellyfin(name).unwrap();
            assert_eq!(r, range, "{name}");
            assert_eq!(r.badge(), badge, "{name}");
            assert_eq!(r.transfer(), transfer, "{name}");
        }
        assert_eq!(VideoRange::from_jellyfin("Unknown"), None);
        assert_eq!(VideoRange::from_jellyfin(""), None);
    }

    #[test]
    fn sdr_never_gets_a_badge() {
        assert_eq!(ColourInfo::sdr().badge(), None);
        assert!(!VideoRange::Sdr.is_hdr());
    }

    #[test]
    fn caps_from_a_real_hdr10_stream_parse() {
        let info = ColourInfo::from_caps(
            Some("bt2100-pq"),
            Some("13250:34500:7500:3000:34000:16000:15635:16450:10000000:1"),
            Some("1000:400"),
        )
        .unwrap();
        assert_eq!(info.range, VideoRange::Hdr10);
        let m = info.mastering.unwrap();
        assert!((m.max_nits - 1000.0).abs() < 1e-3);
        assert!((m.min_nits - 0.0001).abs() < 1e-6);
        assert!((m.red.0 - 0.265).abs() < 1e-4);
        assert!((m.white.0 - 0.3127).abs() < 1e-4);
        let l = info.light.unwrap();
        assert_eq!(
            (l.max_content_nits, l.max_frame_average_nits),
            (1000.0, 400.0)
        );
    }

    #[test]
    fn caps_hlg_and_sdr_and_unknown() {
        assert_eq!(
            ColourInfo::from_caps(Some("bt2100-hlg"), None, None)
                .unwrap()
                .range,
            VideoRange::Hlg
        );
        assert_eq!(
            ColourInfo::from_caps(Some("bt709"), None, None)
                .unwrap()
                .range,
            VideoRange::Sdr
        );
        assert_eq!(ColourInfo::from_caps(Some("2:4:5:6"), None, None), None);
        assert_eq!(ColourInfo::from_caps(None, None, None), None);
    }

    #[test]
    fn malformed_metadata_is_dropped_not_guessed() {
        assert_eq!(parse_mastering_display_info("1:2:3"), None);
        assert_eq!(parse_mastering_display_info("a:b:c:d:e:f:g:h:i:j"), None);
        assert_eq!(parse_mastering_display_info("0:0:0:0:0:0:0:0:0:0"), None);
        assert_eq!(parse_content_light_level("0:0"), None);
        assert_eq!(parse_content_light_level("1000"), None);
    }
}
