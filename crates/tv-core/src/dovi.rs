use serde::{Deserialize, Serialize};

use crate::colour::VideoRange;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DoviInfo {
    pub profile: u8,
    pub level: u8,
    pub bl_compat_id: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoviPath {
    BaseHdr10,
    BaseHlg,
    MapWithRpu,
}

impl DoviInfo {
    pub fn from_jellyfin(
        profile: Option<u64>,
        level: Option<u64>,
        bl_compat_id: Option<u64>,
    ) -> Option<DoviInfo> {
        let profile = u8::try_from(profile?).ok().filter(|p| *p > 0)?;
        Some(DoviInfo {
            profile,
            level: level.and_then(|l| u8::try_from(l).ok()).unwrap_or(0),
            bl_compat_id: bl_compat_id.and_then(|c| u8::try_from(c).ok()).unwrap_or(0),
        })
    }

    pub fn path(&self) -> Option<DoviPath> {
        match (self.profile, self.bl_compat_id) {
            (5, _) | (10, 0) | (_, 2) => Some(DoviPath::MapWithRpu),
            (7, _) | (_, 1) => Some(DoviPath::BaseHdr10),
            (_, 4) => Some(DoviPath::BaseHlg),
            _ => None,
        }
    }

    pub fn range(&self) -> Option<VideoRange> {
        Some(match self.path()? {
            DoviPath::BaseHdr10 => VideoRange::DolbyVisionHdr10,
            DoviPath::BaseHlg => VideoRange::DolbyVisionHlg,
            DoviPath::MapWithRpu => VideoRange::DolbyVision,
        })
    }

    pub fn label(&self) -> String {
        match (self.profile, self.bl_compat_id) {
            (p, c) if c != 0 => format!("{p}.{c}"),
            (p, _) => p.to_string(),
        }
    }
}

pub const SOURCE_LABEL: &str = "Dolby Vision";

pub fn badge_for(path: DoviPath) -> &'static str {
    match path {
        DoviPath::BaseHdr10 => "Dolby Vision (plays as HDR10)",
        DoviPath::BaseHlg => "Dolby Vision (plays as HLG)",
        DoviPath::MapWithRpu => "Dolby Vision (mapped by tvbench)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(p: u64, c: u64) -> DoviInfo {
        DoviInfo::from_jellyfin(Some(p), Some(6), Some(c)).unwrap()
    }

    #[test]
    fn every_profile_has_one_path() {
        let cases = [
            (5, 0, Some(DoviPath::MapWithRpu)),
            (7, 6, Some(DoviPath::BaseHdr10)),
            (7, 0, Some(DoviPath::BaseHdr10)),
            (8, 1, Some(DoviPath::BaseHdr10)),
            (8, 2, Some(DoviPath::MapWithRpu)),
            (8, 4, Some(DoviPath::BaseHlg)),
            (10, 0, Some(DoviPath::MapWithRpu)),
            (10, 1, Some(DoviPath::BaseHdr10)),
            (10, 4, Some(DoviPath::BaseHlg)),
            (8, 0, None),
            (4, 0, None),
        ];
        for (p, c, want) in cases {
            assert_eq!(info(p, c).path(), want, "profile {p} compat {c}");
        }
    }

    #[test]
    fn badges_never_claim_dolby_vision_output() {
        for path in [DoviPath::BaseHdr10, DoviPath::BaseHlg, DoviPath::MapWithRpu] {
            let b = badge_for(path);
            assert!(b.starts_with("Dolby Vision ("), "{b}");
            assert!(
                b.contains("plays as") || b.contains("mapped by tvbench"),
                "{b}"
            );
            assert!(!b.to_lowercase().contains("certified"), "{b}");
        }
        assert_eq!(
            badge_for(DoviPath::BaseHdr10),
            "Dolby Vision (plays as HDR10)"
        );
        assert_eq!(
            badge_for(DoviPath::MapWithRpu),
            "Dolby Vision (mapped by tvbench)"
        );
    }

    #[test]
    fn missing_or_zero_profile_is_no_claim() {
        assert_eq!(DoviInfo::from_jellyfin(None, Some(6), Some(1)), None);
        assert_eq!(DoviInfo::from_jellyfin(Some(0), None, None), None);
        assert_eq!(DoviInfo::from_jellyfin(Some(999), None, None), None);
    }

    #[test]
    fn labels_read_like_the_profile_names() {
        assert_eq!(info(8, 1).label(), "8.1");
        assert_eq!(info(5, 0).label(), "5");
        assert_eq!(info(7, 6).label(), "7.6");
    }
}
