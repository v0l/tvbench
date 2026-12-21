use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigDirProblem {
    pub path: PathBuf,
    pub reason: String,
}

impl ConfigDirProblem {
    pub fn message(&self) -> String {
        format!(
            "Settings cannot be saved: {} is not writable ({}). Nothing will be remembered.",
            self.path.display(),
            self.reason
        )
    }
}

pub fn check(dir: &Path) -> Result<(), ConfigDirProblem> {
    let fail = |e: std::io::Error| ConfigDirProblem {
        path: dir.to_path_buf(),
        reason: e.to_string(),
    };
    std::fs::create_dir_all(dir).map_err(fail)?;
    let probe = dir.join(format!(".write-probe-{}", std::process::id()));
    std::fs::write(&probe, b"").map_err(fail)?;
    let _ = std::fs::remove_file(&probe);
    std::fs::read_dir(dir).map_err(fail)?;
    Ok(())
}

pub fn problem(dir: &Path) -> Option<ConfigDirProblem> {
    check(dir).err()
}

pub fn fallback_log_config_dir() -> PathBuf {
    std::env::temp_dir().join("tvbench-startup-fallback")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("tvbench-cfgaccess-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn writable_dir_is_fine() {
        let d = scratch("ok");
        assert!(check(&d.join("config")).is_ok());
    }

    #[test]
    fn unusable_dir_reports_path_and_reason() {
        let d = scratch("blocked");
        let blocker = d.join("config");
        std::fs::write(&blocker, b"x").unwrap();
        let p = problem(&blocker.join("inner")).expect("problem");
        assert!(p.path.ends_with("inner"));
        assert!(!p.reason.is_empty());
        let m = p.message();
        assert!(m.contains("inner") && m.contains(&p.reason), "{m}");
    }

    #[test]
    fn app_shows_the_unwritable_config_dir_on_screen() {
        let d = scratch("app");
        let blocker = d.join("config");
        std::fs::write(&blocker, b"x").unwrap();
        let problem = problem(&blocker.join("inner")).unwrap();
        let mut app = crate::app::App::new();
        app.report_config_problem(&problem);
        let shown = app.toast_text().unwrap_or_default();
        assert!(
            shown.contains("inner") && shown.contains(&problem.reason),
            "{shown}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn read_only_dir_is_a_problem() {
        use std::os::unix::fs::PermissionsExt;
        let d = scratch("ro");
        let dir = d.join("config");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let is_root = std::fs::write(dir.join("t"), b"").is_ok();
        let result = problem(&dir);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        if !is_root {
            assert!(result.is_some());
        }
    }
}
