use std::fmt;

use serde::{Deserialize, Serialize};

use crate::count::counted;
use crate::redact::{carries_secret, host_only};
use crate::registry::{Config, CredentialStore, ProviderEntry};

use super::manage::{Book, PATH_SLOT, URL_SLOT};
use super::spec::auto_id;

pub const KIND: &str = "tvbench-sources";
const VERSION: u32 = 1;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Secrets {
    #[serde(default)]
    credential: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct SharedSource {
    entry: ProviderEntry,
    #[serde(default)]
    secrets: Secrets,
}

impl SharedSource {
    fn read(entry: &ProviderEntry, creds: &dyn CredentialStore) -> SharedSource {
        SharedSource {
            secrets: Secrets {
                credential: entry.credentials.as_deref().and_then(|r| creds.get(r)),
                url: creds.get(&format!("{}.{URL_SLOT}", entry.id)),
                path: creds.get(&format!("{}.{PATH_SLOT}", entry.id)),
            },
            entry: entry.clone(),
        }
    }

    fn same_source(&self, other: &SharedSource) -> bool {
        let (a, b) = (&self.entry, &other.entry);
        a.kind == b.kind
            && a.url == b.url
            && a.path == b.path
            && a.options == b.options
            && self.secrets.url == other.secrets.url
            && self.secrets.path == other.secrets.path
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Bundle {
    version: u32,
    sources: Vec<SharedSource>,
}

impl fmt::Debug for Bundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bundle({})", counted(self.sources.len(), "source"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    pub id: String,
    pub kind: String,
    pub name: Option<String>,
    pub address: Option<String>,
    pub has_secret: bool,
    pub already_here: bool,
}

impl Bundle {
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(self).map_err(|_| "The sources could not be packed".to_string())
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Bundle, String> {
        let bundle: Bundle = serde_json::from_slice(bytes)
            .map_err(|_| "This is not a list of tvbench sources".to_string())?;
        if bundle.version != VERSION {
            return Err(format!(
                "These sources are in format {}, this tvbench reads format {VERSION}",
                bundle.version
            ));
        }
        let config = Config {
            providers: bundle.sources.iter().map(|s| s.entry.clone()).collect(),
        };
        Config::parse(&config.to_toml()).map_err(|e| e.to_string())?;
        Ok(bundle)
    }
}

impl Book {
    pub fn bundle(&self) -> Result<Bundle, String> {
        let creds = self.credentials();
        Ok(Bundle {
            version: VERSION,
            sources: self
                .config()?
                .providers
                .iter()
                .map(|e| SharedSource::read(e, creds.as_ref()))
                .collect(),
        })
    }

    pub fn preview(&self, bundle: &Bundle) -> Result<Vec<Incoming>, String> {
        let mine = self.bundle()?;
        Ok(bundle
            .sources
            .iter()
            .map(|s| Incoming {
                id: s.entry.id.clone(),
                kind: s.entry.kind.clone(),
                name: s.entry.name.clone(),
                address: s.entry.url.as_deref().or(s.entry.path.as_deref()).map(|a| {
                    if carries_secret(a) {
                        host_only(a)
                    } else {
                        a.to_string()
                    }
                }),
                has_secret: s.secrets != Secrets::default(),
                already_here: mine.sources.iter().any(|m| m.same_source(s)),
            })
            .collect())
    }

    pub fn take(&mut self, bundle: &Bundle) -> Result<Vec<String>, String> {
        let mut here = self.bundle()?.sources;
        let mut config = self.config()?;
        let creds = self.credentials();
        let mut added = Vec::new();
        for shared in &bundle.sources {
            if here.iter().any(|m| m.same_source(shared)) {
                continue;
            }
            let ids: Vec<String> = config.providers.iter().map(|p| p.id.clone()).collect();
            let mut entry = shared.entry.clone();
            if ids.contains(&entry.id) {
                let name = entry.name.as_deref().unwrap_or("");
                entry.id = auto_id(name, &entry.kind, &ids);
            }
            let Secrets {
                credential,
                url,
                path,
            } = &shared.secrets;
            entry.credentials = credential.is_some().then(|| entry.id.clone());
            for (reference, secret) in [
                (entry.id.clone(), credential),
                (format!("{}.{URL_SLOT}", entry.id), url),
                (format!("{}.{PATH_SLOT}", entry.id), path),
            ] {
                if let Some(secret) = secret {
                    creds.set(&reference, secret)?;
                }
            }
            added.push(entry.id.clone());
            here.push(shared.clone());
            config.providers.push(entry);
        }
        self.replace_all(config)?;
        log::info!("took {}", counted(added.len(), "shared source"));
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::registry::MemoryCredentials;

    const CANARY: &str = "canary-s3cret";

    fn entry(id: &str, kind: &str, url: &str) -> ProviderEntry {
        ProviderEntry {
            id: id.to_string(),
            kind: kind.to_string(),
            enabled: true,
            name: None,
            url: Some(url.to_string()),
            path: None,
            credentials: None,
            options: Default::default(),
        }
    }

    fn book(entries: Vec<ProviderEntry>, secrets: &[(&str, &str)]) -> Book {
        let creds = Arc::new(MemoryCredentials::default());
        for (reference, secret) in secrets {
            creds.set(reference, secret).unwrap();
        }
        Book::in_memory(Config { providers: entries }, creds)
    }

    fn sender() -> Book {
        let mut server = entry("home", "jellyfin", "http://nas:8096");
        server.credentials = Some("home".into());
        let list = entry("tv", "iptv", "http://lists.example");
        book(
            vec![server, list],
            &[
                ("home", CANARY),
                ("tv.url", "http://lists.example/?token=canary-s3cret"),
            ],
        )
    }

    fn received() -> Bundle {
        Bundle::from_bytes(&sender().bundle().unwrap().to_bytes().unwrap()).unwrap()
    }

    #[test]
    fn a_preview_changes_nothing_and_shows_no_secret() {
        let here = book(Vec::new(), &[]);
        let bundle = received();
        let rows = here.preview(&bundle).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.has_secret && !r.already_here));
        assert!(!format!("{rows:?} {bundle:?}").contains(CANARY));
        assert!(here.config().unwrap().providers.is_empty());
    }

    #[test]
    fn taken_sources_keep_their_secrets_in_the_credential_store() {
        let mut here = book(Vec::new(), &[]);
        assert_eq!(here.take(&received()).unwrap(), ["home", "tv"]);
        let config = here.config().unwrap();
        assert_eq!(config, sender().config().unwrap());
        assert!(!config.to_toml().contains(CANARY));
        assert_eq!(here.credentials().get("home").as_deref(), Some(CANARY));
        assert!(here.credentials().get("tv.url").unwrap().contains(CANARY));
    }

    #[test]
    fn a_taken_id_gets_a_new_one_and_the_old_secret_stays() {
        let mut other = entry("home", "jellyfin", "http://other:8096");
        other.credentials = Some("home".into());
        let mut here = book(vec![other], &[("home", "mine")]);
        let added = here.take(&received()).unwrap();
        assert_eq!(added.len(), 2);
        assert_ne!(added[0], "home");
        assert_eq!(here.credentials().get("home").as_deref(), Some("mine"));
        assert_eq!(here.credentials().get(&added[0]).as_deref(), Some(CANARY));
    }

    #[test]
    fn taking_twice_adds_nothing() {
        let mut here = book(Vec::new(), &[]);
        here.take(&received()).unwrap();
        assert!(here.take(&received()).unwrap().is_empty());
        assert_eq!(here.config().unwrap().providers.len(), 2);
    }

    #[test]
    fn a_bad_bundle_is_refused_without_quoting_it() {
        let bad = [
            format!("not json {CANARY}"),
            r#"{"version":2,"sources":[]}"#.to_string(),
            r#"{"version":1,"sources":[{"entry":{"id":"a:b","type":"x","name":null,"url":null,"path":null,"credentials":null}}]}"#.to_string(),
        ];
        for text in bad {
            let error = Bundle::from_bytes(text.as_bytes()).unwrap_err();
            assert!(!error.contains(CANARY));
        }
    }
}
