use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, params};

use crate::db::{Db, Result};
use crate::migrations;

pub const FILE: &str = "library.db";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServiceRow {
    pub key: String,
    pub name: String,
    pub number: u32,
    pub kind: String,
    pub scrambled: bool,
    pub service_id: u16,
    pub tune: Option<String>,
    pub pids: String,
    pub url: Option<String>,
    pub provider_name: String,
    pub bouquets: String,
    pub lcn: Option<u32>,
    pub hd: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgressRow {
    pub plan: String,
    pub complete: bool,
    pub done: String,
    pub queued: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BookRow {
    pub services: Vec<ServiceRow>,
    pub progress: ProgressRow,
    pub tot_offset_minutes: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventRow {
    pub service_id: u16,
    pub start: i64,
    pub stop: i64,
    pub title: String,
    pub text: String,
    pub genre: String,
    pub rating: String,
    pub crid_series: String,
    pub crid_episode: String,
    pub image_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub body: String,
    pub fetched_at: i64,
    pub ttl_secs: i64,
}

impl Entry {
    pub fn fresh(&self, now: i64) -> bool {
        self.fetched_at + self.ttl_secs > now
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: i64,
    pub kind: String,
    pub key: String,
    pub payload: String,
    pub attempts: i64,
}

#[derive(Clone)]
pub struct LibraryStore {
    db: Db,
}

impl LibraryStore {
    pub fn open(dir: &Path) -> Result<LibraryStore> {
        LibraryStore::open_at(dir, migrations::LIBRARY.len())
    }

    pub fn open_at(dir: &Path, schema: usize) -> Result<LibraryStore> {
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        Ok(LibraryStore {
            db: Db::open(&dir.join(FILE), false, migrations::LIBRARY, schema)?,
        })
    }

    pub fn path(&self) -> PathBuf {
        self.db.path().to_path_buf()
    }

    pub fn schema(&self) -> Result<usize> {
        self.db.version()
    }

    pub fn latest(&self) -> usize {
        self.db.latest()
    }

    pub fn bytes(&self) -> u64 {
        self.db.size()
    }

    pub fn integrity(&self) -> Result<String> {
        self.db
            .read(|c| c.query_row("PRAGMA integrity_check", [], |r| r.get(0)))
    }

    pub fn clear(&self) -> Result<()> {
        self.db.write(|t| {
            for table in [
                "books",
                "services",
                "scan_progress",
                "events",
                "guide_state",
                "metadata_entries",
                "queue",
                "posters",
            ] {
                t.execute(&format!("DELETE FROM {table}"), [])?;
            }
            Ok(())
        })
    }

    pub fn clear_metadata(&self) -> Result<()> {
        self.db
            .write(|t| t.execute("DELETE FROM metadata_entries", []).map(|_| ()))
    }

    pub fn metadata_bytes(&self) -> u64 {
        self.db
            .read(|c| {
                c.query_row(
                    "SELECT COALESCE(SUM(LENGTH(body) + LENGTH(key)), 0) FROM metadata_entries",
                    [],
                    |r| r.get::<_, i64>(0),
                )
            })
            .map(|n| n as u64)
            .unwrap_or(0)
    }

    pub fn has_book(&self, provider: &str) -> bool {
        self.db
            .read(|c| {
                c.query_row("SELECT 1 FROM books WHERE provider = ?1", [provider], |_| Ok(()))
                    .optional()
            })
            .ok()
            .flatten()
            .is_some()
    }

    pub fn book(&self, provider: &str) -> BookRow {
        self.db
            .read(|c| {
                let mut s = c.prepare(
                    "SELECT key, name, number, kind, scrambled, service_id, tune, pids, url,
                     provider_name, bouquets, lcn, hd
                     FROM services WHERE provider = ?1 ORDER BY position",
                )?;
                let services = s
                    .query_map([provider], |r| {
                        Ok(ServiceRow {
                            key: r.get(0)?,
                            name: r.get(1)?,
                            number: r.get(2)?,
                            kind: r.get(3)?,
                            scrambled: r.get::<_, i64>(4)? != 0,
                            service_id: r.get(5)?,
                            tune: r.get(6)?,
                            pids: r.get(7)?,
                            url: r.get(8)?,
                            provider_name: r.get(9)?,
                            bouquets: r.get(10)?,
                            lcn: r.get(11)?,
                            hd: r.get::<_, i64>(12)? != 0,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let progress = c
                    .query_row(
                        "SELECT plan, complete, done, queued FROM scan_progress WHERE provider = ?1",
                        [provider],
                        |r| {
                            Ok(ProgressRow {
                                plan: r.get(0)?,
                                complete: r.get::<_, i64>(1)? != 0,
                                done: r.get(2)?,
                                queued: r.get(3)?,
                            })
                        },
                    )
                    .optional()?
                    .unwrap_or_default();
                let tot_offset_minutes = c
                    .query_row(
                        "SELECT tot_offset_minutes FROM books WHERE provider = ?1",
                        [provider],
                        |r| r.get(0),
                    )
                    .optional()?
                    .flatten();
                Ok(BookRow {
                    services,
                    progress,
                    tot_offset_minutes,
                })
            })
            .unwrap_or_default()
    }

    pub fn save_book(&self, provider: &str, book: &BookRow) -> Result<()> {
        self.db.write(|t| {
            t.execute("DELETE FROM services WHERE provider = ?1", [provider])?;
            for (i, s) in book.services.iter().enumerate() {
                t.execute(
                    "INSERT OR REPLACE INTO services
                     (provider, key, position, name, number, kind, scrambled, service_id, tune, pids, url,
                      provider_name, bouquets, lcn, hd)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                    params![
                        provider,
                        s.key,
                        i as i64,
                        s.name,
                        s.number,
                        s.kind,
                        s.scrambled as i64,
                        s.service_id,
                        s.tune,
                        s.pids,
                        s.url,
                        s.provider_name,
                        s.bouquets,
                        s.lcn,
                        s.hd as i64
                    ],
                )?;
            }
            t.execute(
                "INSERT OR REPLACE INTO scan_progress (provider, plan, complete, done, queued)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    provider,
                    book.progress.plan,
                    book.progress.complete as i64,
                    book.progress.done,
                    book.progress.queued
                ],
            )?;
            t.execute(
                "INSERT INTO books (provider, tot_offset_minutes, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(provider) DO UPDATE SET
                 tot_offset_minutes = excluded.tot_offset_minutes, updated_at = excluded.updated_at",
                params![provider, book.tot_offset_minutes, crate::now()],
            )?;
            Ok(())
        })
    }

    pub fn guide(&self, provider: &str) -> (i64, Vec<EventRow>) {
        self.db
            .read(|c| {
                let fetched = c
                    .query_row(
                        "SELECT guide_fetched_at FROM books WHERE provider = ?1",
                        [provider],
                        |r| r.get(0),
                    )
                    .optional()?
                    .unwrap_or(0);
                let mut s = c.prepare(
                    "SELECT service_id, start, stop, title, text, genre, rating,
                     crid_series, crid_episode, image_url FROM events
                     WHERE provider = ?1 ORDER BY service_id, start",
                )?;
                let rows = s
                    .query_map([provider], |r| {
                        Ok(EventRow {
                            service_id: r.get(0)?,
                            start: r.get(1)?,
                            stop: r.get(2)?,
                            title: r.get(3)?,
                            text: r.get(4)?,
                            genre: r.get(5)?,
                            rating: r.get(6)?,
                            crid_series: r.get(7)?,
                            crid_episode: r.get(8)?,
                            image_url: r.get(9)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok((fetched, rows))
            })
            .unwrap_or_default()
    }

    pub fn save_guide(&self, provider: &str, fetched_at: i64, events: &[EventRow]) -> Result<()> {
        self.db.write(|t| {
            t.execute("DELETE FROM events WHERE provider = ?1", [provider])?;
            for e in events {
                t.execute(
                    "INSERT OR REPLACE INTO events
                     (provider, service_id, start, stop, title, text, genre, rating,
                      crid_series, crid_episode, image_url)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        provider,
                        e.service_id,
                        e.start,
                        e.stop,
                        e.title,
                        e.text,
                        e.genre,
                        e.rating,
                        e.crid_series,
                        e.crid_episode,
                        e.image_url
                    ],
                )?;
            }
            t.execute(
                "INSERT INTO books (provider, guide_fetched_at, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(provider) DO UPDATE SET
                 guide_fetched_at = excluded.guide_fetched_at, updated_at = excluded.updated_at",
                params![provider, fetched_at, crate::now()],
            )?;
            Ok(())
        })
    }

    pub fn guide_state(&self, provider: &str) -> Option<String> {
        self.db
            .read(|c| {
                c.query_row(
                    "SELECT state FROM guide_state WHERE provider = ?1",
                    [provider],
                    |r| r.get(0),
                )
                .optional()
            })
            .ok()
            .flatten()
    }

    pub fn save_guide_state(&self, provider: &str, state: &str) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "INSERT OR REPLACE INTO guide_state (provider, state, updated_at) VALUES (?1, ?2, ?3)",
                params![provider, state, crate::now()],
            )
            .map(|_| ())
        })
    }

    pub fn put_entry(
        &self,
        service: &str,
        kind: &str,
        key: &str,
        body: &str,
        ttl_secs: i64,
        now: i64,
    ) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "INSERT OR REPLACE INTO metadata_entries (service, kind, key, body, fetched_at, ttl_secs)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![service, kind, key, body, now, ttl_secs],
            )
            .map(|_| ())
        })
    }

    pub fn get_entry(&self, service: &str, kind: &str, key: &str) -> Option<Entry> {
        self.db
            .read(|c| {
                c.query_row(
                    "SELECT body, fetched_at, ttl_secs FROM metadata_entries
                     WHERE service = ?1 AND kind = ?2 AND key = ?3",
                    [service, kind, key],
                    |r| {
                        Ok(Entry {
                            body: r.get(0)?,
                            fetched_at: r.get(1)?,
                            ttl_secs: r.get(2)?,
                        })
                    },
                )
                .optional()
            })
            .ok()
            .flatten()
    }

    pub fn expire_entries(&self, now: i64) -> Result<usize> {
        self.db.write(|t| {
            t.execute(
                "DELETE FROM metadata_entries WHERE fetched_at + ttl_secs <= ?1",
                [now],
            )
        })
    }

    pub fn push_job(&self, kind: &str, key: &str, payload: &str, now: i64) -> Result<bool> {
        self.db.write(|t| {
            t.execute(
                "INSERT OR IGNORE INTO queue (kind, key, payload, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![kind, key, payload, now],
            )
            .map(|n| n > 0)
        })
    }

    pub fn pop_job(&self, now: i64, lease_secs: i64) -> Result<Option<Job>> {
        self.db.write(|t| {
            let job = t
                .query_row(
                    "SELECT id, kind, key, payload, attempts FROM queue
                     WHERE lease_until <= ?1 ORDER BY id LIMIT 1",
                    [now],
                    |r| {
                        Ok(Job {
                            id: r.get(0)?,
                            kind: r.get(1)?,
                            key: r.get(2)?,
                            payload: r.get(3)?,
                            attempts: r.get(4)?,
                        })
                    },
                )
                .optional()?;
            if let Some(j) = &job {
                t.execute(
                    "UPDATE queue SET lease_until = ?1, attempts = attempts + 1 WHERE id = ?2",
                    params![now + lease_secs, j.id],
                )?;
            }
            Ok(job)
        })
    }

    pub fn finish_job(&self, id: i64) -> Result<()> {
        self.db
            .write(|t| t.execute("DELETE FROM queue WHERE id = ?1", [id]).map(|_| ()))
    }

    pub fn queue_len(&self) -> usize {
        self.db
            .read(|c| c.query_row("SELECT COUNT(*) FROM queue", [], |r| r.get::<_, i64>(0)))
            .map(|n| n as usize)
            .unwrap_or(0)
    }

    pub fn poster_touch(&self, key: &str, size: u64, now: i64) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "INSERT OR REPLACE INTO posters (key, size, touched_at) VALUES (?1, ?2, ?3)",
                params![key, size as i64, now],
            )
            .map(|_| ())
        })
    }

    pub fn poster_forget(&self, key: &str) -> Result<()> {
        self.db
            .write(|t| t.execute("DELETE FROM posters WHERE key = ?1", [key]).map(|_| ()))
    }

    pub fn poster_total(&self) -> u64 {
        self.db
            .read(|c| c.query_row("SELECT COALESCE(SUM(size), 0) FROM posters", [], |r| r.get::<_, i64>(0)))
            .map(|n| n as u64)
            .unwrap_or(0)
    }

    pub fn poster_oldest(&self, limit: usize) -> Vec<String> {
        self.db
            .read(|c| {
                let mut s = c.prepare("SELECT key FROM posters ORDER BY touched_at, key LIMIT ?1")?;
                let rows = s.query_map([limit as i64], |r| r.get(0))?;
                rows.collect()
            })
            .unwrap_or_default()
    }

    pub fn counts(&self) -> Result<BTreeMap<String, i64>> {
        self.db.read(|c| {
            let mut out = BTreeMap::new();
            for table in [
                "books",
                "services",
                "events",
                "metadata_entries",
                "queue",
                "posters",
            ] {
                let n = c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
                out.insert(table.to_string(), n);
            }
            Ok(out)
        })
    }
}
