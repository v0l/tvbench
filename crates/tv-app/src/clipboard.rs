pub trait Clipboard: Send {
    fn get(&mut self) -> Option<String>;
    fn set(&mut self, text: &str);
    fn primary(&mut self) -> Option<String> {
        None
    }
}

#[derive(Default)]
pub struct MemoryClipboard {
    text: Option<String>,
}

impl Clipboard for MemoryClipboard {
    fn get(&mut self) -> Option<String> {
        self.text.clone()
    }

    fn set(&mut self, text: &str) {
        self.text = Some(text.to_string());
    }
}

pub type SystemAccess = (
    fn() -> Option<String>,
    fn(&str) -> bool,
    fn() -> Option<String>,
);

static SYSTEM: std::sync::OnceLock<SystemAccess> = std::sync::OnceLock::new();

pub fn provide_system(access: SystemAccess) {
    if SYSTEM.set(access).is_err() {
        log::warn!("the system clipboard was provided twice, keeping the first");
    }
}

pub fn system() -> SystemClipboard {
    SystemClipboard::over(SYSTEM.get().copied())
}

pub struct SystemClipboard {
    access: Option<SystemAccess>,
    fallback: MemoryClipboard,
}

impl SystemClipboard {
    pub fn over(access: Option<SystemAccess>) -> SystemClipboard {
        SystemClipboard {
            access,
            fallback: MemoryClipboard::default(),
        }
    }

    pub fn reaches_the_system(&self) -> bool {
        self.access.is_some()
    }
}

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> Option<String> {
        self.access
            .and_then(|(get, _, _)| get())
            .or_else(|| self.fallback.get())
    }

    fn set(&mut self, text: &str) {
        self.fallback.set(text);
        if let Some((_, set, _)) = self.access
            && !set(text)
        {
            log::warn!("the system clipboard did not take the text, kept in the app only");
        }
    }

    fn primary(&mut self) -> Option<String> {
        self.access.and_then(|(_, _, primary)| primary())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static OUTSIDE: Mutex<Option<String>> = Mutex::new(None);

    fn outside_get() -> Option<String> {
        OUTSIDE.lock().unwrap().clone()
    }

    fn outside_set(text: &str) -> bool {
        *OUTSIDE.lock().unwrap() = Some(text.to_string());
        true
    }

    fn refusing_get() -> Option<String> {
        None
    }

    fn refusing_set(_text: &str) -> bool {
        false
    }

    #[test]
    fn copy_and_paste_work_with_and_without_a_system_clipboard() {
        let mut with = SystemClipboard::over(Some((outside_get, outside_set, refusing_get)));
        assert!(with.reaches_the_system());
        with.set("from the app");
        assert_eq!(outside_get().as_deref(), Some("from the app"));
        outside_set("from another app");
        assert_eq!(with.get().as_deref(), Some("from another app"));

        let mut without = SystemClipboard::over(None);
        assert!(!without.reaches_the_system());
        assert_eq!(without.get(), None);
        without.set("kept in the app");
        assert_eq!(without.get().as_deref(), Some("kept in the app"));

        let mut refused = SystemClipboard::over(Some((refusing_get, refusing_set, refusing_get)));
        refused.set("still pastes here");
        assert_eq!(
            refused.get().as_deref(),
            Some("still pastes here"),
            "a system clipboard that refuses never loses the text inside the app"
        );
    }
}
