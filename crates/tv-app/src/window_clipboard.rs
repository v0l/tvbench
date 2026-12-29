use std::sync::Mutex;

static BOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

fn with<T>(act: impl FnOnce(&mut arboard::Clipboard) -> Option<T>) -> Option<T> {
    let mut board = BOARD.lock().unwrap_or_else(|e| e.into_inner());
    if board.is_none() {
        *board = arboard::Clipboard::new().ok();
    }
    board.as_mut().and_then(act)
}

fn get() -> Option<String> {
    with(|board| board.get_text().ok())
}

fn set(text: &str) -> bool {
    with(|board| board.set_text(text.to_string()).ok()).is_some()
}

fn primary() -> Option<String> {
    use glass_bench::clipboard::{Clipboard, Selection};
    with(|board| {
        Clipboard::read(board, Selection::Primary)
            .inspect_err(|e| log::warn!("no primary selection to paste: {e:#}"))
            .ok()
    })
}

pub const ACCESS: crate::clipboard::SystemAccess = (get, set, primary);
