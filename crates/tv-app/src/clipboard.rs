pub trait Clipboard: Send {
    fn get(&mut self) -> Option<String>;
    fn set(&mut self, text: &str);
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

#[cfg(feature = "desktop")]
#[derive(Default)]
pub struct SystemClipboard {
    inner: Option<arboard::Clipboard>,
    fallback: MemoryClipboard,
}

#[cfg(feature = "desktop")]
impl SystemClipboard {
    fn open(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.inner.is_none() {
            self.inner = arboard::Clipboard::new().ok();
        }
        self.inner.as_mut()
    }
}

#[cfg(feature = "desktop")]
impl Clipboard for SystemClipboard {
    fn get(&mut self) -> Option<String> {
        match self.open().and_then(|c| c.get_text().ok()) {
            Some(t) => Some(t),
            None => self.fallback.get(),
        }
    }

    fn set(&mut self, text: &str) {
        let ok = self
            .open()
            .map(|c| c.set_text(text.to_string()).is_ok())
            .unwrap_or(false);
        if !ok {
            self.fallback.set(text);
        }
    }
}
