use std::path::Path;

pub const FAILURE_FILE: &str = "direct-display-failure.txt";
pub const DEFAULT_DIAG_DIR: &str = "/data/tvbench/diag";

pub fn window_system_reachable(var: &dyn Fn(&str) -> Option<String>) -> bool {
    ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"]
        .iter()
        .any(|k| var(k).is_some_and(|v| !v.is_empty()))
}

pub fn window_system_from_env() -> bool {
    window_system_reachable(&|k| std::env::var(k).ok())
}

pub fn record_failure(error: &anyhow::Error, diag_dir: Option<&Path>, window: bool) {
    let line = if window {
        format!("{error}, falling back to the window path")
    } else {
        format!("{error}, no Wayland or X display to fall back to")
    };
    log::error!("{line}");
    let dir = diag_dir.unwrap_or(Path::new(DEFAULT_DIAG_DIR));
    if std::fs::create_dir_all(dir).is_ok() {
        std::fs::write(dir.join(FAILURE_FILE), format!("{line}\n")).ok();
    }
}

pub fn run_with_fallback(
    requested: bool,
    window_reachable: bool,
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
            record_failure(&e, diag_dir, window_reachable);
            if window_reachable { window() } else { Err(e) }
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
    fn without_a_wayland_or_x_display_the_window_path_is_never_tried() {
        let dir = tempfile::tempdir().unwrap();
        let window_ran = Cell::new(false);
        let out = run_with_fallback(
            true,
            false,
            || Err(stage_error("seat")),
            || {
                window_ran.set(true);
                Err(anyhow::anyhow!(
                    "neither WAYLAND_DISPLAY nor WAYLAND_SOCKET nor DISPLAY"
                ))
            },
            Some(dir.path()),
        );
        assert!(!window_ran.get());
        let err = out.unwrap_err().to_string();
        assert!(err.contains("failed at seat"), "{err}");
        let text = std::fs::read_to_string(dir.path().join(FAILURE_FILE)).unwrap();
        assert!(text.contains("no Wayland or X display"), "{text}");
    }

    #[test]
    fn a_window_system_is_reachable_only_with_a_display_variable() {
        let none = |_: &str| None;
        assert!(!window_system_reachable(&none));
        let empty = |_: &str| Some(String::new());
        assert!(!window_system_reachable(&empty));
        for key in ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"] {
            let one = move |k: &str| (k == key).then(|| "x".to_string());
            assert!(window_system_reachable(&one), "{key}");
        }
    }

    #[test]
    fn without_the_request_the_direct_code_is_never_called() {
        let dir = tempfile::tempdir().unwrap();
        let direct_ran = Cell::new(false);
        let window_ran = Cell::new(false);
        run_with_fallback(
            false,
            true,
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
            true,
            || Err(stage_error("seat")),
            || Err(anyhow::anyhow!("no compositor")),
            Some(dir.path()),
        );
        assert!(out.is_err());
        assert!(dir.path().join(FAILURE_FILE).exists());
    }
}
