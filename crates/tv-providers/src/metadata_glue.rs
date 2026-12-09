use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tv_core::metadata::enricher::{Enricher, Services, system_clock};
use tv_core::metadata::{MetadataService, TMDB, TVDB, pin_ref, secret_ref};
use tv_store::{ConfigStore, LibraryStore};

use crate::tmdb::Tmdb;
use crate::tvdb::Tvdb;

pub fn services(config: ConfigStore, language: String) -> Services {
    let cache: Mutex<HashMap<String, Arc<dyn MetadataService>>> = Mutex::new(HashMap::new());
    Arc::new(move |id: &str| {
        let key = config.secret(&secret_ref(id)).filter(|k| !k.trim().is_empty())?;
        let pin = config.secret(&pin_ref(id)).unwrap_or_default();
        let ident = format!("{id}\u{1}{key}\u{1}{pin}\u{1}{language}");
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = guard.get(&ident) {
            return Some(s.clone());
        }
        let made: Arc<dyn MetadataService> = match id {
            TMDB => Arc::new(match config.meta("metadata_tmdb_url").ok().flatten() {
                Some(base) => Tmdb::with_base(&base, &key, &language, Duration::from_secs(10)),
                None => Tmdb::new(&key, &language),
            }),
            TVDB => Arc::new(match config.meta("metadata_tvdb_url").ok().flatten() {
                Some(base) => Tvdb::with_base(&base, &key, &pin, Duration::from_secs(10)),
                None => Tvdb::new(&key, &pin),
            }),
            _ => return None,
        };
        guard.retain(|k, _| !k.starts_with(&format!("{id}\u{1}")));
        guard.insert(ident, made.clone());
        Some(made)
    })
}

pub fn enricher(config: ConfigStore, library: LibraryStore, language: &str) -> Enricher {
    Enricher::new(
        config.clone(),
        library,
        services(config, language.to_string()),
        system_clock(),
    )
}

pub const IMAGE_DEADLINE: Duration = Duration::from_secs(20);

pub fn scrub_for_tests(text: &str, secret: &str) -> String {
    crate::metadata_http::scrub(text, secret)
}
