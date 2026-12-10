mod db;
mod migrations;
pub mod paths;

pub mod config;
pub mod library;
pub mod settings;
pub mod work;

pub use config::{Check, ConfigStore, Imported, ProviderRecord};
pub use db::{BUSY_TIMEOUT, Result, WriteStats, write_stats};
pub use library::{BookRow, Entry, EventRow, LibraryStore, ProgressRow, ServiceRow};
pub use work::{WorkCounts, WorkRow, WorkState};
pub use settings::Key;

pub const CONFIG_SCHEMA: usize = migrations::CONFIG.len();
pub const LIBRARY_SCHEMA: usize = migrations::LIBRARY.len();

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
