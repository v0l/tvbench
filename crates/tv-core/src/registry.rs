use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::media::MediaItem;
use crate::provider::*;
use crate::sources::{ConfigSpec, Connector};

fn failure_level(e: &ProviderError) -> log::Level {
    match e {
        ProviderError::Cancelled => log::Level::Debug,
        _ => log::Level::Warn,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub name: Option<String>,
    pub url: Option<String>,
    pub path: Option<String>,
    pub credentials: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default, rename = "provider")]
    pub providers: Vec<ProviderEntry>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ConfigError {
    #[error("config is not valid toml: {0}")]
    Parse(String),
    #[error("provider id {0} is used twice")]
    DuplicateId(String),
    #[error("provider id {0:?} is not allowed")]
    BadId(String),
    #[error("inline secret in field {0}: store credentials in the keychain, not the config")]
    InlineSecret(String),
}

const SECRET_KEYS: [&str; 6] = [
    "password",
    "token",
    "api_key",
    "apikey",
    "secret",
    "access_token",
];

impl Config {
    pub fn parse(text: &str) -> Result<Config, ConfigError> {
        let raw: toml::Value =
            toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
        if let Some(arr) = raw.get("provider").and_then(|p| p.as_array()) {
            for p in arr {
                if let Some(t) = p.as_table() {
                    for k in t.keys() {
                        if SECRET_KEYS.contains(&k.to_lowercase().as_str()) {
                            return Err(ConfigError::InlineSecret(k.clone()));
                        }
                    }
                    if let Some(o) = t.get("options").and_then(|o| o.as_table()) {
                        for k in o.keys() {
                            if SECRET_KEYS.contains(&k.to_lowercase().as_str()) {
                                return Err(ConfigError::InlineSecret(k.clone()));
                            }
                        }
                    }
                }
            }
        }
        let cfg: Config = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
        let mut seen = Vec::new();
        for p in &cfg.providers {
            if p.id.is_empty() || p.id.contains(':') || p.id.contains(char::is_whitespace) {
                return Err(ConfigError::BadId(p.id.clone()));
            }
            if seen.contains(&p.id) {
                return Err(ConfigError::DuplicateId(p.id.clone()));
            }
            seen.push(p.id.clone());
        }
        Ok(cfg)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }
}

pub trait CredentialStore: Send + Sync {
    fn get(&self, reference: &str) -> Option<String>;
    fn set(&self, reference: &str, secret: &str) -> Result<(), String>;
    fn remove(&self, reference: &str);
}

#[derive(Default)]
pub struct MemoryCredentials(Mutex<HashMap<String, String>>);

impl CredentialStore for MemoryCredentials {
    fn get(&self, reference: &str) -> Option<String> {
        self.0.lock().unwrap().get(reference).cloned()
    }
    fn set(&self, reference: &str, secret: &str) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .insert(reference.to_string(), secret.to_string());
        Ok(())
    }
    fn remove(&self, reference: &str) {
        self.0.lock().unwrap().remove(reference);
    }
}

pub struct BuildContext<'a> {
    pub entry: &'a ProviderEntry,
    pub credentials: &'a dyn CredentialStore,
}

pub type Factory =
    Arc<dyn Fn(&BuildContext<'_>) -> Result<Arc<dyn Provider>, ProviderError> + Send + Sync>;

pub type Wrapper = Arc<dyn Fn(Arc<dyn Provider>) -> Arc<dyn Provider> + Send + Sync>;

#[derive(Default, Clone)]
pub struct Registry {
    wrapper: Option<Wrapper>,
    factories: Arc<HashMap<String, Factory>>,
    specs: Arc<HashMap<String, ConfigSpec>>,
    connectors: Arc<HashMap<String, Arc<dyn Connector>>>,
    all: Vec<ProviderEntry>,
    instances: Vec<(ProviderEntry, Arc<dyn Provider>)>,
}

#[derive(Clone, Debug)]
pub struct MergedRow {
    pub key: String,
    pub title: String,
    pub role: RowRole,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct BadgedItem {
    pub item: MediaItem,
    pub badge: String,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_wrapper(&mut self, wrapper: Wrapper) {
        self.wrapper = Some(wrapper);
    }

    pub fn register_type(&mut self, spec: ConfigSpec, factory: Factory) {
        let kind = spec.kind.to_string();
        Arc::make_mut(&mut self.factories).insert(kind.clone(), factory);
        Arc::make_mut(&mut self.specs).insert(kind, spec);
    }

    pub fn factory_of(&self, kind: &str) -> Option<Factory> {
        self.factories.get(kind).cloned()
    }

    pub fn set_connector(&mut self, kind: &str, connector: Arc<dyn Connector>) {
        Arc::make_mut(&mut self.connectors).insert(kind.to_string(), connector);
    }

    pub fn connector(&self, kind: &str) -> Option<Arc<dyn Connector>> {
        self.connectors.get(kind).cloned()
    }

    pub fn config_spec(&self, kind: &str) -> Option<&ConfigSpec> {
        self.specs.get(kind)
    }

    pub fn types(&self) -> Vec<&ConfigSpec> {
        let mut v: Vec<&ConfigSpec> = self.specs.values().collect();
        v.sort_by_key(|s| s.kind);
        v
    }

    pub fn listed_types(&self) -> Vec<&ConfigSpec> {
        let order = [
            "jellyfin",
            "emby",
            "local_folder",
            "radio",
            "dlna",
            "remote",
        ];
        let mut v: Vec<&ConfigSpec> = self.specs.values().filter(|s| s.listed).collect();
        v.sort_by_key(|s| {
            (
                order
                    .iter()
                    .position(|k| *k == s.kind)
                    .unwrap_or(order.len()),
                s.kind,
            )
        });
        v
    }

    pub fn configured(&self) -> &[ProviderEntry] {
        &self.all
    }

    pub fn build_entry(
        &self,
        entry: &ProviderEntry,
        credentials: &dyn CredentialStore,
    ) -> Result<Arc<dyn Provider>, ProviderError> {
        let f = self
            .factories
            .get(&entry.kind)
            .ok_or(ProviderError::Unsupported)?;
        f(&BuildContext { entry, credentials })
    }

    pub fn has_type(&self, kind: &str) -> bool {
        self.factories.contains_key(kind)
    }

    pub fn build(
        &mut self,
        cfg: &Config,
        credentials: &dyn CredentialStore,
    ) -> Vec<(String, ProviderError)> {
        self.instances.clear();
        self.all = cfg.providers.clone();
        let mut failures = Vec::new();
        for entry in cfg.providers.iter().filter(|e| e.enabled) {
            let Some(f) = self.factories.get(&entry.kind) else {
                log::warn!(
                    "provider {} ({}) not created: this build has no such type",
                    entry.id,
                    entry.kind
                );
                failures.push((entry.id.clone(), ProviderError::Unsupported));
                continue;
            };
            match f(&BuildContext { entry, credentials }) {
                Ok(p) => {
                    log::info!(
                        "provider {} ({}) created{}",
                        entry.id,
                        entry.kind,
                        entry
                            .url
                            .as_deref()
                            .map(|u| format!(" for {}", crate::redact::place(u)))
                            .unwrap_or_default()
                    );
                    let p = match &self.wrapper {
                        Some(w) => w(p),
                        None => p,
                    };
                    self.instances.push((entry.clone(), p))
                }
                Err(e) => {
                    log::warn!("provider {} ({}) not created: {e}", entry.id, entry.kind);
                    failures.push((entry.id.clone(), e))
                }
            }
        }
        failures
    }

    pub fn add_instance(&mut self, entry: ProviderEntry, p: Arc<dyn Provider>) {
        self.all.push(entry.clone());
        self.instances.push((entry, p));
    }

    pub fn move_instance(&mut self, id: &str, to: usize) {
        if let Some(i) = self.instances.iter().position(|(e, _)| e.id == id) {
            let item = self.instances.remove(i);
            let to = to.min(self.instances.len());
            self.instances.insert(to, item);
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.all.retain(|e| e.id != id);
        self.instances.retain(|(e, _)| e.id != id);
    }

    pub fn providers(&self) -> Vec<Arc<dyn Provider>> {
        self.instances.iter().map(|(_, p)| p.clone()).collect()
    }

    pub fn entries(&self) -> Vec<&ProviderEntry> {
        self.instances.iter().map(|(e, _)| e).collect()
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn Provider>> {
        self.instances
            .iter()
            .find(|(e, _)| e.id == id)
            .map(|(_, p)| p.clone())
    }

    pub fn to_config(&self) -> Config {
        Config {
            providers: self.all.clone(),
        }
    }

    pub fn badge(&self, provider_id: &str) -> String {
        self.instances
            .iter()
            .find(|(e, _)| e.id == provider_id)
            .map(|(e, p)| {
                e.name
                    .clone()
                    .unwrap_or_else(|| p.display_name().to_string())
            })
            .unwrap_or_else(|| provider_id.to_string())
    }

    pub fn host_of_badge(&self, badge: &str) -> Option<String> {
        self.instances
            .iter()
            .find(|(e, _)| self.badge(&e.id) == badge)
            .and_then(|(e, _)| e.url.as_deref().map(crate::network::host_of))
    }

    pub fn host_of_id(&self, id: &str) -> Option<String> {
        self.instances
            .iter()
            .find(|(e, _)| e.id == id)
            .and_then(|(e, _)| e.url.as_deref().map(crate::network::host_of))
    }

    pub async fn diagnose(&self, ctx: &Ctx) -> Vec<(String, ProviderError)> {
        let mut out = Vec::new();
        for (entry, p) in &self.instances {
            if let Err(e) = p.health(ctx).await {
                log::log!(failure_level(&e), "provider {} health check failed: {e}", entry.id);
                out.push((self.badge(&entry.id), e));
            } else if let Some(b) = p.browse()
                && let Err(e) = b.home_rows(ctx).await
            {
                log::log!(failure_level(&e), "provider {} home rows failed: {e}", entry.id);
                out.push((self.badge(&entry.id), e));
            } else {
                log::debug!("provider {} healthy", entry.id);
            }
        }
        out
    }

    pub async fn merged_rows(&self, ctx: &Ctx) -> Vec<MergedRow> {
        let mut out: Vec<MergedRow> = Vec::new();
        for (entry, p) in &self.instances {
            let Some(b) = p.browse() else { continue };
            let rows = match b.home_rows(ctx).await {
                Ok(rows) => rows,
                Err(e) => {
                    log::log!(failure_level(&e), "provider {} home rows failed: {e}", entry.id);
                    continue;
                }
            };
            log::debug!("provider {} gave {} home rows", entry.id, rows.len());
            for r in rows {
                let shared = matches!(r.role, RowRole::ContinueWatching | RowRole::NextUp);
                let key = if shared {
                    format!("{:?}", r.role)
                } else {
                    format!("{}/{}", entry.id, r.id)
                };
                if let Some(m) = out.iter_mut().find(|m| m.key == key) {
                    m.sources.push(format!("{}/{}", entry.id, r.id));
                } else {
                    let title = if shared || self.instances.len() == 1 {
                        r.title.clone()
                    } else {
                        format!("{} on {}", r.title, self.badge(&entry.id))
                    };
                    out.push(MergedRow {
                        key,
                        title,
                        role: r.role,
                        sources: vec![format!("{}/{}", entry.id, r.id)],
                    });
                }
            }
        }
        out.sort_by_key(|r| match r.role {
            RowRole::ContinueWatching => 0,
            RowRole::NextUp => 1,
            RowRole::Latest => 2,
            RowRole::Collection => 3,
        });
        out
    }

    pub async fn row_items(
        &self,
        ctx: &Ctx,
        row: &MergedRow,
        limit: usize,
    ) -> ProviderResult<Vec<BadgedItem>> {
        let mut out = Vec::new();
        let mut last_err = None;
        for src in &row.sources {
            let Some((pid, rid)) = src.split_once('/') else {
                continue;
            };
            let Some(p) = self.get(pid) else { continue };
            let Some(b) = p.browse() else { continue };
            match b.row_items(ctx, rid, PageRequest::first(limit)).await {
                Ok(page) => {
                    let badge = self.badge(pid);
                    out.extend(page.items.into_iter().map(|item| BadgedItem {
                        item,
                        badge: badge.clone(),
                    }));
                }
                Err(e) => {
                    log::log!(failure_level(&e), "provider {pid} row {rid} failed: {e}");
                    last_err = Some(e)
                }
            }
        }
        if out.is_empty()
            && let Some(e) = last_err
        {
            return Err(e);
        }
        out.truncate(limit);
        Ok(out)
    }

    pub async fn search(&self, ctx: &Ctx, q: &str, limit: usize) -> Vec<BadgedItem> {
        let mut out = Vec::new();
        for (entry, p) in &self.instances {
            let Some(s) = p.search() else { continue };
            if let Ok(page) = s.search(ctx, q, PageRequest::first(limit)).await {
                let badge = self.badge(&entry.id);
                out.extend(page.items.into_iter().map(|item| BadgedItem {
                    item,
                    badge: badge.clone(),
                }));
            }
        }
        rank_merged(q, out)
    }

    pub async fn suggest(&self, ctx: &Ctx, q: &str) -> Option<String> {
        let mut names = Vec::new();
        for (_, p) in &self.instances {
            if let Some(s) = p.search() {
                names.extend(s.names(ctx).await);
            }
        }
        crate::text_match::closest(q, names)
    }
}

fn rank_merged(q: &str, hits: Vec<BadgedItem>) -> Vec<BadgedItem> {
    let mut m = crate::text_match::Matcher::new(q);
    let mut scored: Vec<(Option<crate::text_match::Score>, usize, BadgedItem)> = hits
        .into_iter()
        .map(|b| {
            let boost = u8::from(b.item.favourite) + u8::from(b.item.resume_secs.is_some());
            let s = m
                .score_item(&b.item.title, &b.item.genres)
                .map(|s| s.with_boost(boost));
            let len = b.item.title.chars().count();
            (s, len, b)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, b)| b).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_abandoned_load_is_not_logged_as_a_warning() {
        assert_eq!(failure_level(&ProviderError::Cancelled), log::Level::Debug);
        assert_eq!(failure_level(&ProviderError::Unsupported), log::Level::Warn);
    }
}
