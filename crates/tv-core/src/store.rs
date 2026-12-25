use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub use tv_store::{ConfigStore, Imported, Key, LibraryStore, ProviderRecord};

use crate::registry::{Config, CredentialStore, ProviderEntry};

pub const PROVIDERS_FILE: &str = "providers.toml";
pub const CREDENTIALS_FILE: &str = "credentials.json";
pub const AUDIO_FILE: &str = "audio.toml";
pub const SUBTITLES_FILE: &str = "subtitles.json";
pub const DEINTERLACE_FILE: &str = "deinterlace.json";
pub const SETUP_FILE: &str = "setup-done";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub files: Vec<(String, usize)>,
}

impl ImportReport {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn line(&self) -> String {
        let parts: Vec<String> = self
            .files
            .iter()
            .map(|(f, n)| format!("{f}: {n}"))
            .collect();
        format!("imported {}", parts.join(", "))
    }
}

static CONFIGS: Mutex<Option<HashMap<PathBuf, ConfigStore>>> = Mutex::new(None);
static LIBRARIES: Mutex<Option<HashMap<PathBuf, LibraryStore>>> = Mutex::new(None);
static REPORTS: Mutex<Vec<(PathBuf, ImportReport)>> = Mutex::new(Vec::new());

pub fn config_store(dir: &Path) -> Result<ConfigStore, String> {
    let mut guard = CONFIGS.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if let Some(s) = map.get(dir)
        && s.exists()
    {
        return Ok(s.clone());
    }
    let store = ConfigStore::open(dir)?;
    let report = import_old_files(dir, &store);
    if !report.is_empty() {
        REPORTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((dir.to_path_buf(), report));
    }
    map.insert(dir.to_path_buf(), store.clone());
    Ok(store)
}

pub fn library_store(dir: &Path) -> Result<LibraryStore, String> {
    let mut guard = LIBRARIES.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if let Some(s) = map.get(dir)
        && s.path().exists()
    {
        return Ok(s.clone());
    }
    let store = LibraryStore::open(dir)?;
    map.insert(dir.to_path_buf(), store.clone());
    Ok(store)
}

pub fn forget_cached(dir: &Path) {
    if let Some(map) = CONFIGS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        map.remove(dir);
    }
    if let Some(map) = LIBRARIES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        map.remove(dir);
    }
}

pub fn take_import_reports(dir: &Path) -> Vec<ImportReport> {
    let mut all = REPORTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mine, rest): (Vec<_>, Vec<_>) = all.drain(..).partition(|(d, _)| d == dir);
    *all = rest;
    mine.into_iter().map(|(_, r)| r).collect()
}

pub fn clear_cache(dir: &Path) -> Result<(), String> {
    library_store(dir)?.clear()
}

pub fn records_of(config: &Config) -> Vec<ProviderRecord> {
    config
        .providers
        .iter()
        .map(|p| ProviderRecord {
            id: p.id.clone(),
            kind: p.kind.clone(),
            enabled: p.enabled,
            name: p.name.clone(),
            url: p.url.clone(),
            path: p.path.clone(),
            credentials: p.credentials.clone(),
            options: p.options.clone(),
        })
        .collect()
}

pub fn config_of(records: Vec<ProviderRecord>) -> Config {
    Config {
        providers: records
            .into_iter()
            .map(|r| ProviderEntry {
                id: r.id,
                kind: r.kind,
                enabled: r.enabled,
                name: r.name,
                url: r.url,
                path: r.path,
                credentials: r.credentials,
                options: r.options,
            })
            .collect(),
    }
}

pub fn is_configured(dir: &Path) -> bool {
    config_store(dir)
        .map(|s| s.setup_done() || s.providers().map(|p| !p.is_empty()).unwrap_or(false))
        .unwrap_or(false)
}

pub fn mark_done(dir: &Path) -> Result<(), String> {
    config_store(dir)?.mark_setup_done()
}

pub fn settings_json<T: serde::de::DeserializeOwned + Default>(
    dir: &Path,
    name: &str,
) -> Option<T> {
    let raw = config_store(dir).ok()?.setting_raw(name).ok().flatten()?;
    serde_json::from_str(&raw).ok()
}

pub fn settings_raw_unreadable(dir: &Path, name: &str) -> bool {
    config_store(dir)
        .ok()
        .and_then(|s| s.setting_raw(name).ok().flatten())
        .is_some_and(|raw| serde_json::from_str::<serde_json::Value>(&raw).is_err())
}

pub fn save_setting<T: serde::Serialize>(dir: &Path, name: &str, value: &T) -> Result<(), String> {
    let json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    config_store(dir)?
        .set_setting_raw(name, &json)
        .inspect(|_| log::debug!("setting {name} saved"))
        .inspect_err(|e| log::warn!("setting {name} not saved: {e}"))
}

pub struct DbCredentials {
    store: ConfigStore,
}

impl DbCredentials {
    pub fn open(dir: &Path) -> Result<DbCredentials, String> {
        Ok(DbCredentials {
            store: config_store(dir)?,
        })
    }
}

impl CredentialStore for DbCredentials {
    fn get(&self, reference: &str) -> Option<String> {
        self.store.secret(reference)
    }

    fn set(&self, reference: &str, secret: &str) -> Result<(), String> {
        self.store.set_secret(reference, secret)
    }

    fn remove(&self, reference: &str) {
        if let Err(e) = self.store.remove_secret(reference) {
            log::warn!("secret {reference} not removed: {e}");
        }
    }
}

pub fn credentials_at(dir: &Path) -> Arc<dyn CredentialStore> {
    match DbCredentials::open(dir) {
        Ok(c) => Arc::new(c),
        Err(e) => {
            log::error!("credentials store not opened, using memory only: {e}");
            Arc::new(crate::registry::MemoryCredentials::default())
        }
    }
}

fn read(dir: &Path, name: &str) -> Option<(PathBuf, Vec<u8>)> {
    let path = dir.join(name);
    fs::read(&path).ok().map(|b| (path, b))
}

fn keep_copy(path: &Path) {
    let mut bak = path.as_os_str().to_owned();
    bak.push(".bak");
    let bak = PathBuf::from(bak);
    if !bak.exists() {
        let _ = fs::copy(path, bak);
    }
}

pub fn mark_imported(path: &Path) {
    let mut to = path.as_os_str().to_owned();
    to.push(".imported");
    let _ = fs::rename(path, PathBuf::from(to));
}

fn import_old_files(dir: &Path, store: &ConfigStore) -> ImportReport {
    let mut report = ImportReport::default();
    let mut done = |name: &str, n: usize| report.files.push((name.to_string(), n));

    if let Some((path, bytes)) = read(dir, PROVIDERS_FILE) {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.trim().is_empty() {
            mark_imported(&path);
        } else {
            match Config::parse(&text) {
                Ok(cfg) => {
                    let records = records_of(&cfg);
                    let n = records.len();
                    let hash = tv_store::sha256_hex(&bytes);
                    if store
                        .import(PROVIDERS_FILE, &hash, Imported::Providers(records))
                        .is_ok()
                    {
                        mark_imported(&path);
                        done(PROVIDERS_FILE, n);
                    }
                }
                Err(e) => {
                    keep_copy(&path);
                    store.set_problem(
                        PROVIDERS_FILE,
                        Some(format!(
                            "{PROVIDERS_FILE} was kept as {PROVIDERS_FILE}.bak and not changed: {e}"
                        )),
                    );
                }
            }
        }
    }

    if let Some((path, bytes)) = read(dir, CREDENTIALS_FILE) {
        match serde_json::from_slice::<HashMap<String, String>>(&bytes) {
            Ok(map) => {
                let mut list: Vec<(String, String)> = map.into_iter().collect();
                list.sort();
                let n = list.len();
                let hash = tv_store::sha256_hex(&bytes);
                if store
                    .import(CREDENTIALS_FILE, &hash, Imported::Secrets(list))
                    .is_ok()
                {
                    mark_imported(&path);
                    done(CREDENTIALS_FILE, n);
                }
            }
            Err(_) if bytes.iter().all(|b| b.is_ascii_whitespace()) => mark_imported(&path),
            Err(_) => {
                keep_copy(&path);
                store.set_problem(
                    CREDENTIALS_FILE,
                    Some(format!(
                        "{CREDENTIALS_FILE} cannot be read, it was kept as {CREDENTIALS_FILE}.bak and not changed"
                    )),
                );
            }
        }
    }

    if let Some((path, bytes)) = read(dir, AUDIO_FILE) {
        let parsed = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|t| toml::from_str::<toml::Value>(t).ok())
            .and_then(|v| serde_json::to_string(&v).ok());
        match parsed {
            Some(json) => {
                let hash = tv_store::sha256_hex(&bytes);
                if store
                    .import(AUDIO_FILE, &hash, Imported::Setting("audio".into(), json))
                    .is_ok()
                {
                    mark_imported(&path);
                    done(AUDIO_FILE, 1);
                }
            }
            None => {
                keep_copy(&path);
                store.set_problem(AUDIO_FILE, Some("audio.toml could not be read".into()));
            }
        }
    }

    for (file, name) in [
        (SUBTITLES_FILE, "subtitles"),
        (DEINTERLACE_FILE, "deinterlace"),
    ] {
        if let Some((path, bytes)) = read(dir, file) {
            let valid = serde_json::from_slice::<serde_json::Value>(&bytes).is_ok();
            if valid {
                let hash = tv_store::sha256_hex(&bytes);
                let json = String::from_utf8_lossy(&bytes).into_owned();
                if store
                    .import(file, &hash, Imported::Setting(name.into(), json))
                    .is_ok()
                {
                    mark_imported(&path);
                    done(file, 1);
                }
            } else {
                keep_copy(&path);
            }
        }
    }

    if let Some((path, bytes)) = read(dir, SETUP_FILE) {
        let hash = tv_store::sha256_hex(&bytes);
        if store.import(SETUP_FILE, &hash, Imported::SetupDone).is_ok() {
            mark_imported(&path);
            done(SETUP_FILE, 1);
        }
    }
    report
}

pub const DEVICE_ONLY_SECRETS: &[&str] = &["report.sender"];

pub fn export_toml(dir: &Path, with_secrets: bool) -> Result<String, String> {
    let store = config_store(dir)?;
    let config = config_of(store.providers()?);
    let mut text = config.to_toml();
    if with_secrets {
        let map: std::collections::BTreeMap<_, _> = store
            .secrets()?
            .into_iter()
            .filter(|(reference, _)| !DEVICE_ONLY_SECRETS.contains(&reference.as_str()))
            .collect();
        let table = toml::to_string_pretty(&map).map_err(|e| e.to_string())?;
        text.push_str("\n[secrets]\n");
        text.push_str(&table);
    }
    Ok(text)
}

pub fn import_toml(dir: &Path, text: &str) -> Result<usize, String> {
    let config = Config::parse(text).map_err(|e| e.to_string())?;
    let secrets: Vec<(String, String)> = toml::from_str::<toml::Value>(text)
        .ok()
        .and_then(|v| v.get("secrets").and_then(|s| s.as_table().cloned()))
        .map(|t| {
            t.into_iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let records = records_of(&config);
    let n = records.len();
    let store = config_store(dir)?;
    store.replace_providers(&records)?;
    for (k, v) in secrets {
        store.set_secret(&k, &v)?;
    }
    Ok(n)
}
