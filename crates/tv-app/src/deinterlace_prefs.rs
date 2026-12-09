use std::fs;
use std::path::Path;

use tv_core::deinterlace::Settings;

const FILE: &str = "deinterlace.json";

pub fn load(dir: &Path) -> Settings {
    fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(dir: &Path, settings: &Settings) {
    let _ = fs::create_dir_all(dir);
    if let Ok(t) = serde_json::to_string_pretty(settings) {
        let path = dir.join(FILE);
        let _ = tv_core::sources::manage::keep_previous(&path);
        let _ = fs::write(path, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::deinterlace::{Mode, Quality};

    #[test]
    fn the_default_is_auto_and_automatic_quality() {
        let dir = tempfile::tempdir().unwrap();
        let s = load(dir.path());
        assert_eq!(s.mode, Mode::Auto);
        assert_eq!(s.quality, Quality::Automatic);
    }

    #[test]
    fn a_saved_choice_comes_back_and_a_broken_file_gives_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let chosen = Settings {
            mode: Mode::Always,
            quality: Quality::Bob,
        };
        save(dir.path(), &chosen);
        assert_eq!(load(dir.path()), chosen);
        fs::write(dir.path().join(FILE), "{not json").unwrap();
        assert_eq!(load(dir.path()), Settings::default());
    }
}
