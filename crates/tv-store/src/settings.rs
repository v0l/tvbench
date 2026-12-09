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
    ("metadata_sources", "{}"),
    ("metadata_threshold", "85"),
];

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
pub const METADATA_SOURCES: Key<std::collections::BTreeMap<String, String>> =
    Key::new("metadata_sources");
pub const METADATA_THRESHOLD: Key<u8> = Key::new("metadata_threshold");

pub const DECLARED: &[&str] = &[
    "render_scale",
    "scroll_anchor",
    "reduced_motion",
    "high_contrast",
    "key_hints",
    "metadata_sources",
    "metadata_threshold",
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
    fn the_constants_match_the_declared_list() {
        let consts = [
            RENDER_SCALE.name,
            SCROLL_ANCHOR.name,
            REDUCED_MOTION.name,
            HIGH_CONTRAST.name,
            KEY_HINTS.name,
            METADATA_SOURCES.name,
            METADATA_THRESHOLD.name,
        ];
        assert_eq!(consts.as_slice(), DECLARED);
    }
}
