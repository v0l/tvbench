pub fn version_label() -> String {
    format!(
        "{} ({})",
        crate::updates::CURRENT_VERSION,
        crate::logging::git_sha()
    )
}

pub fn banner() -> String {
    format!("{} {}", tv_core::about::APP_NAME, version_label())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_is_the_name_the_version_and_the_build_commit() {
        let b = banner();
        assert!(b.starts_with("tvbench "));
        assert!(b.contains(env!("CARGO_PKG_VERSION")));
        assert!(b.ends_with(&format!("({})", crate::logging::git_sha())));
    }

    #[test]
    fn the_startup_log_and_the_version_row_print_the_same_banner() {
        let dir = std::env::temp_dir();
        let first = crate::logging::startup_lines(&dir, &dir).remove(0);
        assert_eq!(first, format!("{} starting", banner()));
    }
}
