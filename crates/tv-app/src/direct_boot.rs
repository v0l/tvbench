use std::path::Path;

pub const FAILURE_FILE: &str = "direct-display-failure.txt";
pub const DEFAULT_DIAG_DIR: &str = "/data/tvbench/diag";

pub fn record_failure(error: &anyhow::Error, diag_dir: Option<&Path>) {
    let line = format!("{error}, falling back to the window path");
    eprintln!("tvbench: {line}");
    log::error!("{line}");
    let dir = diag_dir.unwrap_or(Path::new(DEFAULT_DIAG_DIR));
    if std::fs::create_dir_all(dir).is_ok() {
        std::fs::write(dir.join(FAILURE_FILE), format!("{line}\n")).ok();
    }
}

pub fn run_with_fallback(
    requested: bool,
    direct: impl FnOnce() -> anyhow::Result<()>,
    window: impl FnOnce() -> anyhow::Result<()>,
    diag_dir: Option<&Path>,
) -> anyhow::Result<()> {
    if !requested {
        return window();
    }
    match direct() {
        Ok(()) => Ok(()),
        Err(e) => {
            record_failure(&e, diag_dir);
            window()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn stage_error(stage: &str) -> anyhow::Error {
        anyhow::anyhow!("direct display failed at {stage}: refused")
    }

    fn fails_at(stage: &str) {
        let dir = tempfile::tempdir().unwrap();
        let window_ran = Cell::new(false);
        let out = run_with_fallback(
            true,
            || Err(stage_error(stage)),
            || {
                window_ran.set(true);
                Ok(())
            },
            Some(dir.path()),
        );
        assert!(out.is_ok());
        assert!(window_ran.get(), "window path did not run after {stage}");
        let text = std::fs::read_to_string(dir.path().join(FAILURE_FILE)).unwrap();
        assert!(text.contains(stage), "{text}");
        assert!(text.contains("falling back to the window path"));
    }

    #[test]
    fn a_scanout_failure_falls_back_to_the_window() {
        fails_at("scanout");
    }

    #[test]
    fn no_seat_falls_back_to_the_window() {
        fails_at("seat");
    }

    #[test]
    fn no_drm_device_falls_back_to_the_window() {
        fails_at("open card");
    }

    #[test]
    fn no_connector_falls_back_to_the_window() {
        fails_at("connector");
    }

    #[test]
    fn a_refused_commit_falls_back_to_the_window() {
        fails_at("present");
    }

    #[test]
    fn a_failed_acquire_check_falls_back_to_the_window() {
        fails_at("acquire");
    }

    #[test]
    fn a_failed_surface_falls_back_to_the_window() {
        fails_at("surface");
    }

    #[test]
    fn without_the_request_the_direct_code_is_never_called() {
        let dir = tempfile::tempdir().unwrap();
        let direct_ran = Cell::new(false);
        let window_ran = Cell::new(false);
        run_with_fallback(
            false,
            || {
                direct_ran.set(true);
                Ok(())
            },
            || {
                window_ran.set(true);
                Ok(())
            },
            Some(dir.path()),
        )
        .unwrap();
        assert!(!direct_ran.get());
        assert!(window_ran.get());
        assert!(!dir.path().join(FAILURE_FILE).exists());
    }

    #[test]
    fn a_working_direct_display_does_not_start_the_window() {
        let window_ran = Cell::new(false);
        run_with_fallback(
            true,
            || Ok(()),
            || {
                window_ran.set(true);
                Ok(())
            },
            None,
        )
        .unwrap();
        assert!(!window_ran.get());
    }

    #[test]
    fn a_failing_window_after_a_failed_direct_start_still_reports_the_error() {
        let dir = tempfile::tempdir().unwrap();
        let out = run_with_fallback(
            true,
            || Err(stage_error("seat")),
            || Err(anyhow::anyhow!("no compositor")),
            Some(dir.path()),
        );
        assert!(out.is_err());
        assert!(dir.path().join(FAILURE_FILE).exists());
    }
}
