pub type Opener = fn(&str) -> bool;

pub fn none(_url: &str) -> bool {
    false
}

pub fn system(url: &str) -> bool {
    match webbrowser::open(url) {
        Ok(()) => {
            log::info!(
                "opened {} in the system browser",
                tv_core::redact::redact(url)
            );
            true
        }
        Err(e) => {
            log::warn!("no browser took {}: {e}", tv_core::redact::redact(url));
            false
        }
    }
}
