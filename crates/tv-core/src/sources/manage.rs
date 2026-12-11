use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::redact::{carries_secret, host_only};
use crate::registry::{Config, CredentialStore, ProviderEntry};

use super::spec::{ConfigSpec, Store, Values, auto_id};

pub const FILE: &str = "providers.toml";
pub const URL_SLOT: &str = "url";
pub const PATH_SLOT: &str = "path";

pub fn values_of(spec: &ConfigSpec, entry: &ProviderEntry) -> Values {
    let mut v = spec.defaults();
    for f in &spec.fields {
        let got = match f.store {
            Store::Id => Some(entry.id.clone()),
            Store::Name => entry.name.clone(),
            Store::Enabled => Some(entry.enabled.to_string()),
            Store::Url => entry.url.clone(),
            Store::Path => entry.path.clone(),
            Store::Option => entry.options.get(f.key).cloned(),
            Store::Credential | Store::Transient => None,
        };
        if let Some(g) = got {
            v.insert(f.key.to_string(), g);
        } else if matches!(f.store, Store::Url | Store::Path | Store::Name) {
            v.insert(f.key.to_string(), String::new());
        }
    }
    v
}

pub fn entry_of(
    spec: &ConfigSpec,
    values: &Values,
    id: &str,
    prior: Option<&ProviderEntry>,
) -> Result<ProviderEntry, String> {
    let mut entry = ProviderEntry {
        id: id.to_string(),
        kind: spec.kind.to_string(),
        enabled: true,
        name: None,
        url: None,
        path: None,
        credentials: prior.and_then(|p| p.credentials.clone()),
        options: Default::default(),
    };
    for f in &spec.fields {
        if !f.applies(values) {
            continue;
        }
        let raw = values.get(f.key).map(String::as_str).unwrap_or("");
        let norm = match f.store {
            Store::Id | Store::Credential | Store::Transient => continue,
            _ => f.normalise(raw)?,
        };
        let some = (!norm.is_empty()).then_some(norm.clone());
        match f.store {
            Store::Name => entry.name = some,
            Store::Enabled => entry.enabled = norm != "false",
            Store::Url => entry.url = some,
            Store::Path => entry.path = some,
            Store::Option => {
                if let Some(v) = some
                    && v != f.default
                {
                    entry.options.insert(f.key.to_string(), v);
                }
            }
            _ => {}
        }
    }
    Ok(entry)
}

pub fn credential_of(spec: &ConfigSpec, values: &Values) -> Option<String> {
    spec.fields
        .iter()
        .find(|f| f.store == Store::Credential)
        .and_then(|f| values.get(f.key))
        .filter(|v| !v.is_empty())
        .cloned()
}

pub fn load(dir: &Path) -> Result<Config, String> {
    let store = crate::store::config_store(dir)?;
    if let Some(problem) = store.problem(FILE) {
        return Err(problem);
    }
    Ok(crate::store::config_of(store.providers()?))
}

pub fn save(dir: &Path, config: &Config) -> Result<(), String> {
    let old = load(dir)?;
    keep_all_sources(&old, config)?;
    save_unchecked(dir, config)
}

pub fn save_removing(dir: &Path, config: &Config) -> Result<(), String> {
    load(dir)?;
    save_unchecked(dir, config)
}

fn keep_all_sources(old: &Config, new: &Config) -> Result<(), String> {
    match old
        .providers
        .iter()
        .find(|o| !new.providers.iter().any(|n| n.id == o.id))
    {
        Some(lost) => Err(format!(
            "Refused to save: it would drop the source {}",
            lost.id
        )),
        None => Ok(()),
    }
}

pub fn keep_previous(path: &Path) -> Result<(), String> {
    let Ok(bytes) = fs::read(path) else {
        return Ok(());
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    let bak = path.with_file_name(format!("{}.bak", name.unwrap_or_default()));
    write_private(&bak, &bytes)
}

fn save_unchecked(dir: &Path, config: &Config) -> Result<(), String> {
    crate::store::config_store(dir)?.replace_providers(&crate::store::records_of(config))
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| e.to_string())?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|e| e.to_string())
}

#[derive(Clone)]
pub struct Book {
    dir: Option<PathBuf>,
    memory: Arc<Mutex<Config>>,
    creds: Arc<dyn CredentialStore>,
}

impl Book {
    pub fn on_disk(dir: PathBuf, creds: Arc<dyn CredentialStore>) -> Book {
        Book {
            dir: Some(dir),
            memory: Arc::default(),
            creds,
        }
    }

    pub fn in_memory(config: Config, creds: Arc<dyn CredentialStore>) -> Book {
        Book {
            dir: None,
            memory: Arc::new(Mutex::new(config)),
            creds,
        }
    }

    pub fn credentials(&self) -> Arc<dyn CredentialStore> {
        self.creds.clone()
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn config(&self) -> Result<Config, String> {
        match &self.dir {
            Some(d) => load(d),
            None => Ok(self.memory.lock().unwrap().clone()),
        }
    }

    pub fn replace_all(&mut self, config: Config) -> Result<Config, String> {
        self.store(config)
    }

    fn store(&mut self, config: Config) -> Result<Config, String> {
        match &self.dir {
            Some(d) => save(d, &config)?,
            None => {
                let mut mem = self.memory.lock().unwrap();
                keep_all_sources(&mem, &config)?;
                *mem = config.clone();
            }
        }
        Ok(config)
    }

    fn store_removing(&mut self, config: Config) -> Result<Config, String> {
        match &self.dir {
            Some(d) => save_removing(d, &config)?,
            None => *self.memory.lock().unwrap() = config.clone(),
        }
        Ok(config)
    }

    pub fn has_credential(&self, entry: &ProviderEntry) -> bool {
        entry
            .credentials
            .as_deref()
            .is_some_and(|r| self.creds.get(r).is_some())
    }

    pub fn add(&mut self, spec: &ConfigSpec, values: &Values) -> Result<(Config, String), String> {
        let mut config = self.config()?;
        let ids: Vec<String> = config.providers.iter().map(|p| p.id.clone()).collect();
        if let Some((_, e)) = spec.validate(values, &ids, false).into_iter().next() {
            return Err(e);
        }
        let typed = values.get("id").map(|s| s.trim()).unwrap_or("");
        let name = values.get("name").map(String::as_str).unwrap_or("");
        let id = if typed.is_empty() {
            auto_id(name, spec.kind, &ids)
        } else {
            typed.to_string()
        };
        let mut entry = entry_of(spec, values, &id, None)?;
        if let Some(secret) = credential_of(spec, values) {
            self.creds.set(&id, &secret)?;
            entry.credentials = Some(id.clone());
        }
        self.keep_url_secrets(spec, &mut entry, &id)?;
        config.providers.push(entry);
        let config = self.store(config)?;
        Ok((config, id))
    }

    pub fn edit(&mut self, spec: &ConfigSpec, id: &str, values: &Values) -> Result<Config, String> {
        let mut config = self.config()?;
        if let Some((_, e)) = spec.validate(values, &[], true).into_iter().next() {
            return Err(e);
        }
        let at = config
            .providers
            .iter()
            .position(|p| p.id == id)
            .ok_or("That source is gone")?;
        let mut entry = entry_of(spec, values, id, Some(&config.providers[at]))?;
        if let Some(secret) = credential_of(spec, values) {
            let reference = entry.credentials.clone().unwrap_or_else(|| id.to_string());
            self.creds.set(&reference, &secret)?;
            entry.credentials = Some(reference);
        }
        self.keep_url_secrets(spec, &mut entry, id)?;
        config.providers[at] = entry;
        self.store(config)
    }

    fn keep_url_secrets(
        &self,
        spec: &ConfigSpec,
        entry: &mut ProviderEntry,
        id: &str,
    ) -> Result<(), String> {
        if !spec.url_secrets {
            return Ok(());
        }
        for (slot, field) in [(URL_SLOT, &mut entry.url), (PATH_SLOT, &mut entry.path)] {
            let reference = format!("{id}.{slot}");
            let Some(typed) = field.clone() else {
                self.creds.remove(&reference);
                continue;
            };
            if carries_secret(&typed) {
                self.creds.set(&reference, &typed)?;
                *field = Some(host_only(&typed));
                continue;
            }
            let kept = self
                .creds
                .get(&reference)
                .is_some_and(|stored| host_only(&stored) == typed);
            if !kept {
                self.creds.remove(&reference);
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> Result<Config, String> {
        let mut config = self.config()?;
        self.creds.remove(&format!("{id}.{URL_SLOT}"));
        self.creds.remove(&format!("{id}.{PATH_SLOT}"));
        if let Some(p) = config.providers.iter().find(|p| p.id == id)
            && let Some(r) = &p.credentials
        {
            self.creds.remove(r);
        }
        config.providers.retain(|p| p.id != id);
        self.store_removing(config)
    }

    pub fn set_enabled(&mut self, id: &str, on: bool) -> Result<Config, String> {
        let mut config = self.config()?;
        let p = config
            .providers
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("That source is gone")?;
        p.enabled = on;
        self.store(config)
    }

    pub fn move_up(&mut self, id: &str) -> Result<Config, String> {
        let mut config = self.config()?;
        let at = config
            .providers
            .iter()
            .position(|p| p.id == id)
            .ok_or("That source is gone")?;
        if at > 0 {
            config.providers.swap(at, at - 1);
        }
        self.store(config)
    }

    pub fn sign_out(&mut self, id: &str) -> Result<Config, String> {
        let mut config = self.config()?;
        let p = config
            .providers
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("That source is gone")?;
        if let Some(r) = p.credentials.take() {
            self.creds.remove(&r);
        }
        self.store(config)
    }

    pub fn set_option(&mut self, id: &str, key: &str, value: &str) -> Result<Config, String> {
        let mut config = self.config()?;
        let p = config
            .providers
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("That source is gone")?;
        if value.is_empty() {
            p.options.remove(key);
        } else {
            p.options.insert(key.to_string(), value.to_string());
        }
        self.store(config)
    }
}
