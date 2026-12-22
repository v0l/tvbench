use std::path::Path;

use lumina_video_core::deinterlace::policy::Settings;

pub fn load(dir: &Path) -> Settings {
    tv_core::store::settings_json(dir, "deinterlace").unwrap_or_default()
}

pub fn save(dir: &Path, settings: &Settings) {
    let _ = tv_core::store::save_setting(dir, "deinterlace", settings);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_video_core::deinterlace::policy::{Mode, Quality};

    #[test]
    fn the_default_is_auto_and_automatic_quality() {
        let dir = tempfile::tempdir().unwrap();
        let s = load(dir.path());
        assert_eq!(s.mode, Mode::Auto);
        assert_eq!(s.quality, Quality::Automatic);
    }

    #[test]
    fn a_saved_choice_comes_back_and_a_broken_old_file_gives_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let chosen = Settings {
            mode: Mode::Always,
            quality: Quality::Bob,
        };
        save(dir.path(), &chosen);
        assert_eq!(load(dir.path()), chosen);
        let old = tempfile::tempdir().unwrap();
        std::fs::write(old.path().join("deinterlace.json"), "{not json").unwrap();
        assert_eq!(load(old.path()), Settings::default());
    }
}
