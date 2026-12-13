use std::path::PathBuf;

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
    tv_store::paths::config_dir()
}

pub fn audio_buffer_history_file(dir: &std::path::Path) -> PathBuf {
    dir.join("audio-buffer-history.tsv")
}
