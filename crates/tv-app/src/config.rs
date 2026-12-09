use std::path::{Path, PathBuf};

thread_local! {
    static DIR_OVERRIDE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

pub fn override_config_dir_on_this_thread(dir: Option<PathBuf>) {
    DIR_OVERRIDE.with(|d| *d.borrow_mut() = dir);
}

pub fn config_dir() -> PathBuf {
    if let Some(d) = DIR_OVERRIDE.with(|d| d.borrow().clone()) {
        return d;
    }
    if let Ok(d) = std::env::var("TVBENCH_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| Path::new(&h).join(".config")))
        .unwrap_or_else(|_| PathBuf::from("/etc"));
    base.join("tvbench")
}
