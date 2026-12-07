use std::fs;
use std::path::Path;

use crate::registry::Config;

pub const MARKER: &str = "setup-done";

pub fn is_configured(dir: &Path) -> bool {
    if dir.join(MARKER).exists() {
        return true;
    }
    let text = fs::read_to_string(dir.join("providers.toml")).unwrap_or_default();
    Config::parse(&text)
        .map(|c| !c.providers.is_empty())
        .unwrap_or(false)
}

pub fn mark_done(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    fs::write(dir.join(MARKER), b"1\n").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("tvb-setup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_saved_source_or_a_skip_marker_counts_as_configured() {
        let dir = temp("configured");
        assert!(!is_configured(&dir));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("providers.toml"),
            "[[provider]]\nid='local'\ntype='local_folder'\npath='/media'\n",
        )
        .unwrap();
        assert!(is_configured(&dir));
        let _ = fs::remove_dir_all(&dir);
        mark_done(&dir).unwrap();
        assert!(is_configured(&dir));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_empty_or_broken_config_counts_as_not_configured() {
        let dir = temp("empty");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("providers.toml"), "not toml [[[").unwrap();
        assert!(!is_configured(&dir));
        fs::write(dir.join("providers.toml"), "").unwrap();
        assert!(!is_configured(&dir));
        let _ = fs::remove_dir_all(dir);
    }
}
