use std::marker::PhantomData;

pub struct Key<T> {
    pub name: &'static str,
    kind: PhantomData<fn() -> T>,
}

impl<T> Key<T> {
    pub const fn new(name: &'static str) -> Key<T> {
        Key {
            name,
            kind: PhantomData,
        }
    }
}

pub const DEFAULTS: &[(&str, &str)] = &[
    ("audio", "{}"),
    ("subtitles", "{}"),
    ("deinterlace", "{}"),
    ("render_scale", "null"),
    ("scroll_anchor", "0.38"),
    ("reduced_motion", "false"),
    ("high_contrast", "false"),
    ("key_hints", "true"),
    ("debug_overlay", "false"),
    ("metadata_sources", "{}"),
    ("metadata_threshold", "85"),
    ("metadata_paused", "false"),
    ("metadata_while_playing", "false"),
    ("metadata_budget", "{}"),
    ("live_list_view", "false"),
    ("guide_background", "true"),
    ("guide_quiet", "0"),
    ("guide_only_idle", "true"),
    ("quality", "\"auto\""),
    ("safe_area", "0"),
    ("screensaver", "2"),
    ("style", "\"cinema\""),
    ("audio_output_preference", "\"Auto\""),
    ("audio_language", "\"auto\""),
    ("refresh_match", "\"Auto\""),
    ("log_level", "\"info\""),
    ("log_cover_minutes", "150"),
    ("log_share_percent", "2"),
];

pub const RETIRED: &[&str] = &["hdr_output"];

pub fn default_json(name: &str) -> Option<&'static str> {
    DEFAULTS.iter().find(|(n, _)| *n == name).map(|(_, d)| *d)
}

pub fn names() -> Vec<&'static str> {
    DEFAULTS.iter().map(|(n, _)| *n).collect()
}

pub const RENDER_SCALE: Key<Option<f32>> = Key::new("render_scale");
pub const SCROLL_ANCHOR: Key<f32> = Key::new("scroll_anchor");
pub const REDUCED_MOTION: Key<bool> = Key::new("reduced_motion");
pub const HIGH_CONTRAST: Key<bool> = Key::new("high_contrast");
pub const KEY_HINTS: Key<bool> = Key::new("key_hints");
pub const DEBUG_OVERLAY: Key<bool> = Key::new("debug_overlay");
pub const METADATA_SOURCES: Key<std::collections::BTreeMap<String, String>> =
    Key::new("metadata_sources");
pub const METADATA_THRESHOLD: Key<u8> = Key::new("metadata_threshold");
pub const METADATA_PAUSED: Key<bool> = Key::new("metadata_paused");
pub const METADATA_WHILE_PLAYING: Key<bool> = Key::new("metadata_while_playing");
pub const METADATA_BUDGET: Key<std::collections::BTreeMap<String, u32>> =
    Key::new("metadata_budget");
pub const LIVE_LIST_VIEW: Key<bool> = Key::new("live_list_view");
pub const GUIDE_BACKGROUND: Key<bool> = Key::new("guide_background");
pub const GUIDE_QUIET: Key<usize> = Key::new("guide_quiet");
pub const GUIDE_ONLY_IDLE: Key<bool> = Key::new("guide_only_idle");
pub const QUALITY: Key<String> = Key::new("quality");
pub const SAFE_AREA: Key<u32> = Key::new("safe_area");
pub const SCREENSAVER: Key<usize> = Key::new("screensaver");
pub const STYLE: Key<String> = Key::new("style");
pub const AUDIO_OUTPUT_PREFERENCE: Key<String> = Key::new("audio_output_preference");
pub const AUDIO_LANGUAGE: Key<String> = Key::new("audio_language");
pub const REFRESH_MATCH: Key<String> = Key::new("refresh_match");
pub const LOG_LEVEL: Key<String> = Key::new("log_level");
pub const LOG_COVER_MINUTES: Key<u64> = Key::new("log_cover_minutes");
pub const LOG_SHARE_PERCENT: Key<u64> = Key::new("log_share_percent");

pub const DECLARED: &[&str] = &[
    "render_scale",
    "scroll_anchor",
    "reduced_motion",
    "high_contrast",
    "key_hints",
    "debug_overlay",
    "metadata_sources",
    "metadata_threshold",
    "metadata_paused",
    "metadata_while_playing",
    "metadata_budget",
    "live_list_view",
    "guide_background",
    "guide_quiet",
    "guide_only_idle",
    "quality",
    "safe_area",
    "screensaver",
    "style",
    "audio_output_preference",
    "audio_language",
    "refresh_match",
    "log_level",
    "log_cover_minutes",
    "log_share_percent",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_declared_key_has_a_default_that_parses() {
        for name in DECLARED {
            let d = default_json(name).unwrap_or_else(|| panic!("{name} has no default"));
            serde_json::from_str::<serde_json::Value>(d).unwrap();
        }
    }

    #[test]
    fn a_retired_key_is_not_a_declared_setting() {
        for name in RETIRED {
            assert!(default_json(name).is_none(), "{name}");
            assert!(!DECLARED.contains(name), "{name}");
        }
    }

    #[test]
    fn the_constants_match_the_declared_list() {
        let consts = [
            RENDER_SCALE.name,
            SCROLL_ANCHOR.name,
            REDUCED_MOTION.name,
            HIGH_CONTRAST.name,
            KEY_HINTS.name,
            DEBUG_OVERLAY.name,
            METADATA_SOURCES.name,
            METADATA_THRESHOLD.name,
            METADATA_PAUSED.name,
            METADATA_WHILE_PLAYING.name,
            METADATA_BUDGET.name,
            LIVE_LIST_VIEW.name,
            GUIDE_BACKGROUND.name,
            GUIDE_QUIET.name,
            GUIDE_ONLY_IDLE.name,
            QUALITY.name,
            SAFE_AREA.name,
            SCREENSAVER.name,
            STYLE.name,
            AUDIO_OUTPUT_PREFERENCE.name,
            AUDIO_LANGUAGE.name,
            REFRESH_MATCH.name,
            LOG_LEVEL.name,
            LOG_COVER_MINUTES.name,
            LOG_SHARE_PERCENT.name,
        ];
        assert_eq!(consts.as_slice(), DECLARED);
    }
}
