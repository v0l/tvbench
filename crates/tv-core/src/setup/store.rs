use std::path::Path;

pub const MARKER: &str = crate::store::SETUP_FILE;

pub fn is_configured(dir: &Path) -> bool {
    crate::store::is_configured(dir)
}

pub fn mark_done(dir: &Path) -> Result<(), String> {
    crate::store::mark_done(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("tvb-setup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_saved_source_or_a_skip_marker_counts_as_configured() {
        let dir = temp("configured");
        assert!(!is_configured(&dir));
        fs::write(
            dir.join("providers.toml"),
            "[[provider]]\nid='local'\ntype='local_folder'\npath='/media'\n",
        )
        .unwrap();
        let other = temp("marker");
        assert!(!is_configured(&other));
        mark_done(&other).unwrap();
        assert!(is_configured(&other));
        let fresh = temp("restored");
        fs::write(
            fresh.join("providers.toml"),
            "[[provider]]\nid='local'\ntype='local_folder'\npath='/media'\n",
        )
        .unwrap();
        assert!(is_configured(&fresh));
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(other);
        let _ = fs::remove_dir_all(fresh);
    }

    #[test]
    fn an_empty_or_broken_config_counts_as_not_configured() {
        let dir = temp("empty");
        fs::write(dir.join("providers.toml"), "not toml [[[").unwrap();
        assert!(!is_configured(&dir));
        let blank = temp("blank");
        fs::write(blank.join("providers.toml"), "").unwrap();
        assert!(!is_configured(&blank));
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(blank);
    }
}
