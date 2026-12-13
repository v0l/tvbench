use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::db::{Db, Result, private_dir};
use crate::migrations;
use crate::settings::{Key, default_json};

pub const FILE: &str = "config.db";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderRecord {
    pub id: String,
    pub kind: String,
    pub enabled: bool,
    pub name: Option<String>,
    pub url: Option<String>,
    pub path: Option<String>,
    pub credentials: Option<String>,
    pub options: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Imported {
    Providers(Vec<ProviderRecord>),
    Secrets(Vec<(String, String)>),
    Setting(String, String),
    SetupDone,
    Favourites(String, Vec<String>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    pub integrity: String,
    pub schema: usize,
    pub latest: usize,
    pub bytes: u64,
}

type Listeners = Arc<Mutex<Vec<Sender<String>>>>;

#[derive(Clone)]
pub struct ConfigStore {
    db: Db,
    dir: PathBuf,
    listeners: Listeners,
    problems: Arc<Mutex<HashMap<String, String>>>,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl ConfigStore {
    pub fn open(dir: &Path) -> Result<ConfigStore> {
        ConfigStore::open_at(dir, migrations::CONFIG.len())
    }

    pub fn open_at(dir: &Path, schema: usize) -> Result<ConfigStore> {
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        private_dir(dir);
        let db = Db::open(&dir.join(FILE), true, migrations::CONFIG, schema)?;
        Ok(ConfigStore {
            db,
            dir: dir.to_path_buf(),
            listeners: Arc::default(),
            problems: Arc::default(),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self) -> &Path {
        self.db.path()
    }

    pub fn exists(&self) -> bool {
        self.db.path().exists()
    }

    pub fn check(&self) -> Result<Check> {
        let integrity = self.db.read(|c| c.query_row("PRAGMA integrity_check", [], |r| r.get(0)))?;
        Ok(Check {
            integrity,
            schema: self.db.version()?,
            latest: self.db.latest(),
            bytes: self.db.size(),
        })
    }

    pub fn set_problem(&self, file: &str, message: Option<String>) {
        let mut p = self.problems.lock().unwrap_or_else(|e| e.into_inner());
        match message {
            Some(m) => {
                p.insert(file.to_string(), m);
            }
            None => {
                p.remove(file);
            }
        }
    }

    pub fn problem(&self, file: &str) -> Option<String> {
        self.problems
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(file)
            .cloned()
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        self.db.read(|c| {
            c.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
                .optional()
        })
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
                [key, value],
            )
            .map(|_| ())
        })
    }

    pub fn meta_with_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>> {
        self.db.read(|c| {
            let mut s = c.prepare("SELECT key, value FROM meta WHERE key LIKE ?1 ORDER BY key")?;
            let rows = s.query_map([format!("{prefix}%")], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect()
        })
    }

    pub fn providers(&self) -> Result<Vec<ProviderRecord>> {
        self.db.read(|c| {
            let mut s = c.prepare(
                "SELECT id, kind, enabled, name, url, path, credentials FROM providers ORDER BY position",
            )?;
            let mut list: Vec<ProviderRecord> = s
                .query_map([], |r| {
                    Ok(ProviderRecord {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        enabled: r.get::<_, i64>(2)? != 0,
                        name: r.get(3)?,
                        url: r.get(4)?,
                        path: r.get(5)?,
                        credentials: r.get(6)?,
                        options: BTreeMap::new(),
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            let mut o = c.prepare("SELECT provider, key, value FROM provider_options")?;
            let rows = o.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?;
            for row in rows {
                let (p, k, v) = row?;
                if let Some(rec) = list.iter_mut().find(|x| x.id == p) {
                    rec.options.insert(k, v);
                }
            }
            Ok(list)
        })
    }

    pub fn replace_providers(&self, list: &[ProviderRecord]) -> Result<()> {
        self.db.write(|t| write_providers(t, list))
    }

    pub fn secret(&self, reference: &str) -> Option<String> {
        self.db
            .read(|c| {
                c.query_row(
                    "SELECT secret FROM secrets WHERE reference = ?1",
                    [reference],
                    |r| r.get(0),
                )
                .optional()
            })
            .ok()
            .flatten()
    }

    pub fn set_secret(&self, reference: &str, secret: &str) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "INSERT OR REPLACE INTO secrets (reference, secret, updated_at) VALUES (?1, ?2, ?3)",
                params![reference, secret, now()],
            )
            .map(|_| ())
        })
    }

    pub fn remove_secret(&self, reference: &str) -> Result<()> {
        self.db.write(|t| {
            t.execute("DELETE FROM secrets WHERE reference = ?1", [reference])
                .map(|_| ())
        })
    }

    pub fn secret_references(&self) -> Result<Vec<String>> {
        self.db.read(|c| {
            let mut s = c.prepare("SELECT reference FROM secrets ORDER BY reference")?;
            let rows = s.query_map([], |r| r.get(0))?;
            rows.collect()
        })
    }

    pub fn secrets(&self) -> Result<Vec<(String, String)>> {
        self.db.read(|c| {
            let mut s = c.prepare("SELECT reference, secret FROM secrets ORDER BY reference")?;
            let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect()
        })
    }

    pub fn setting_raw(&self, name: &str) -> Result<Option<String>> {
        self.db.read(|c| {
            c.query_row("SELECT value FROM settings WHERE key = ?1", [name], |r| r.get(0))
                .optional()
        })
    }

    pub fn set_setting_raw(&self, name: &str, json: &str) -> Result<()> {
        if default_json(name).is_none() {
            return Err(format!("{name} is not a setting"));
        }
        serde_json::from_str::<serde_json::Value>(json)
            .map_err(|e| format!("{name} is not valid json: {e}"))?;
        self.db.write(|t| {
            t.execute(
                "INSERT OR REPLACE INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
                params![name, json, now()],
            )
            .map(|_| ())
        })?;
        self.notify(name);
        Ok(())
    }

    pub fn delete_setting(&self, name: &str) -> Result<()> {
        self.db.write(|t| {
            t.execute("DELETE FROM settings WHERE key = ?1", params![name])
                .map(|_| ())
        })
    }

    pub fn forget_retired_settings(&self) -> Vec<&'static str> {
        let mut gone = Vec::new();
        for name in crate::settings::RETIRED {
            if matches!(self.setting_raw(name), Ok(Some(_))) && self.delete_setting(name).is_ok() {
                gone.push(*name);
            }
        }
        gone
    }

    pub fn setting<T: DeserializeOwned + Default>(&self, key: &Key<T>) -> T {
        let stored = self.setting_raw(key.name).ok().flatten();
        let from_stored = stored.and_then(|s| serde_json::from_str(&s).ok());
        from_stored
            .or_else(|| default_json(key.name).and_then(|d| serde_json::from_str(d).ok()))
            .unwrap_or_default()
    }

    pub fn set_setting<T: Serialize>(&self, key: &Key<T>, value: &T) -> Result<()> {
        let json = serde_json::to_string(value).map_err(|e| e.to_string())?;
        self.set_setting_raw(key.name, &json)
    }

    pub fn setting_value(&self, name: &str) -> Result<String> {
        match default_json(name) {
            None => Err(format!("{name} is not a setting")),
            Some(d) => Ok(self.setting_raw(name)?.unwrap_or_else(|| d.to_string())),
        }
    }

    pub fn stored_settings(&self) -> Result<Vec<(String, String)>> {
        self.db.read(|c| {
            let mut s = c.prepare("SELECT key, value FROM settings ORDER BY key")?;
            let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect()
        })
    }

    pub fn subscribe(&self) -> Receiver<String> {
        let (tx, rx) = channel();
        self.listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(tx);
        rx
    }

    fn notify(&self, name: &str) {
        let mut l = self.listeners.lock().unwrap_or_else(|e| e.into_inner());
        l.retain(|tx| tx.send(name.to_string()).is_ok());
    }

    pub fn favourites(&self, provider: &str) -> Vec<String> {
        self.db
            .read(|c| {
                let mut s = c.prepare(
                    "SELECT item FROM favourites WHERE provider = ?1 ORDER BY position",
                )?;
                let rows = s.query_map([provider], |r| r.get(0))?;
                rows.collect()
            })
            .unwrap_or_default()
    }

    pub fn set_favourite(&self, provider: &str, item: &str, on: bool) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "DELETE FROM favourites WHERE provider = ?1 AND item = ?2",
                [provider, item],
            )?;
            if on {
                t.execute(
                    "INSERT INTO favourites (provider, item, position)
                     VALUES (?1, ?2, COALESCE((SELECT MAX(position) + 1 FROM favourites WHERE provider = ?1), 0))",
                    [provider, item],
                )?;
            }
            Ok(())
        })
    }

    pub fn set_favourites(&self, provider: &str, items: &[String]) -> Result<()> {
        self.db.write(|t| {
            t.execute("DELETE FROM favourites WHERE provider = ?1", [provider])?;
            for (i, item) in items.iter().enumerate() {
                t.execute(
                    "INSERT OR IGNORE INTO favourites (provider, item, position) VALUES (?1, ?2, ?3)",
                    params![provider, item, i as i64],
                )?;
            }
            Ok(())
        })
    }

    pub fn override_of(&self, scope: &str, item: &str) -> Option<String> {
        self.db
            .read(|c| {
                c.query_row(
                    "SELECT value FROM overrides WHERE scope = ?1 AND item = ?2",
                    [scope, item],
                    |r| r.get(0),
                )
                .optional()
            })
            .ok()
            .flatten()
    }

    pub fn set_override(&self, scope: &str, item: &str, value: &str) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "INSERT OR REPLACE INTO overrides (scope, item, value, updated_at) VALUES (?1, ?2, ?3, ?4)",
                params![scope, item, value, now()],
            )
            .map(|_| ())
        })
    }

    pub fn remove_override(&self, scope: &str, item: &str) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "DELETE FROM overrides WHERE scope = ?1 AND item = ?2",
                [scope, item],
            )
            .map(|_| ())
        })
    }

    pub fn setup_done(&self) -> bool {
        self.db
            .read(|c| {
                c.query_row("SELECT 1 FROM setup WHERE key = 'done'", [], |_| Ok(()))
                    .optional()
            })
            .ok()
            .flatten()
            .is_some()
    }

    pub fn mark_setup_done(&self) -> Result<()> {
        self.db.write(|t| {
            t.execute("INSERT OR REPLACE INTO setup (key, value) VALUES ('done', '1')", [])
                .map(|_| ())
        })
    }

    pub fn import(&self, file: &str, hash: &str, data: Imported) -> Result<()> {
        let touched = match &data {
            Imported::Setting(name, _) => Some(name.clone()),
            _ => None,
        };
        self.db.write(|t| {
            match &data {
                Imported::Providers(list) => write_providers(t, list)?,
                Imported::Secrets(list) => {
                    for (r, s) in list {
                        t.execute(
                            "INSERT OR REPLACE INTO secrets (reference, secret, updated_at) VALUES (?1, ?2, ?3)",
                            params![r, s, now()],
                        )?;
                    }
                }
                Imported::Setting(name, json) => {
                    t.execute(
                        "INSERT OR REPLACE INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
                        params![name, json, now()],
                    )?;
                }
                Imported::SetupDone => {
                    t.execute(
                        "INSERT OR REPLACE INTO setup (key, value) VALUES ('done', '1')",
                        [],
                    )?;
                }
                Imported::Favourites(provider, items) => {
                    t.execute("DELETE FROM favourites WHERE provider = ?1", [provider])?;
                    for (i, item) in items.iter().enumerate() {
                        t.execute(
                            "INSERT OR IGNORE INTO favourites (provider, item, position) VALUES (?1, ?2, ?3)",
                            params![provider, item, i as i64],
                        )?;
                    }
                }
            }
            t.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
                [format!("import.{file}"), hash.to_string()],
            )?;
            t.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('imported_at', ?1)",
                [now().to_string()],
            )?;
            Ok(())
        })?;
        if let Some(n) = touched {
            self.notify(&n);
        }
        Ok(())
    }

    pub fn clear_secrets_and_providers_for_tests(&self) -> Result<()> {
        self.db.write(|t| {
            t.execute_batch("DELETE FROM providers; DELETE FROM secrets;")
                .map(|_| ())
        })
    }
}

fn write_providers(t: &rusqlite::Transaction, list: &[ProviderRecord]) -> rusqlite::Result<()> {
    t.execute("DELETE FROM provider_options", [])?;
    t.execute("DELETE FROM providers", [])?;
    for (i, p) in list.iter().enumerate() {
        t.execute(
            "INSERT INTO providers (id, position, kind, enabled, name, url, path, credentials)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![p.id, i as i64, p.kind, p.enabled as i64, p.name, p.url, p.path, p.credentials],
        )?;
        for (k, v) in &p.options {
            t.execute(
                "INSERT INTO provider_options (provider, key, value) VALUES (?1, ?2, ?3)",
                [&p.id, k, v],
            )?;
        }
    }
    Ok(())
}
