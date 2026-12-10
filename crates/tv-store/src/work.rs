use std::sync::mpsc::{Receiver, channel};

use rusqlite::{OptionalExtension, params, params_from_iter};

use crate::db::Result;
use crate::library::LibraryStore;

pub const PRIORITY_SWEEP: i64 = 10;
pub const PRIORITY_BROWSED: i64 = 50;
pub const PRIORITY_VISIBLE: i64 = 100;
pub const PRIORITY_DETAILS: i64 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkState {
    Pending,
    Leased,
    Done,
    Failed,
    Skipped,
}

impl WorkState {
    pub const ALL: [WorkState; 5] = [
        WorkState::Pending,
        WorkState::Leased,
        WorkState::Done,
        WorkState::Failed,
        WorkState::Skipped,
    ];

    pub fn key(self) -> &'static str {
        match self {
            WorkState::Pending => "pending",
            WorkState::Leased => "leased",
            WorkState::Done => "done",
            WorkState::Failed => "failed",
            WorkState::Skipped => "skipped",
        }
    }

    pub fn parse(s: &str) -> WorkState {
        WorkState::ALL
            .into_iter()
            .find(|w| w.key() == s)
            .unwrap_or(WorkState::Pending)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRow {
    pub id: i64,
    pub source: String,
    pub key: String,
    pub kind: String,
    pub state: WorkState,
    pub priority: i64,
    pub attempts: i64,
    pub next_try_at: i64,
    pub lease_until: i64,
    pub last_error: String,
    pub detail: String,
    pub payload: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkCounts {
    pub pending: usize,
    pub leased: usize,
    pub done: usize,
    pub failed: usize,
    pub skipped: usize,
}

impl WorkCounts {
    pub fn open(&self) -> usize {
        self.pending + self.leased
    }

    pub fn total(&self) -> usize {
        self.pending + self.leased + self.done + self.failed + self.skipped
    }
}

const COLUMNS: &str = "id, source, key, kind, state, priority, attempts, next_try_at, lease_until, last_error, detail, payload";

fn row_of(r: &rusqlite::Row) -> rusqlite::Result<WorkRow> {
    Ok(WorkRow {
        id: r.get(0)?,
        source: r.get(1)?,
        key: r.get(2)?,
        kind: r.get(3)?,
        state: WorkState::parse(&r.get::<_, String>(4)?),
        priority: r.get(5)?,
        attempts: r.get(6)?,
        next_try_at: r.get(7)?,
        lease_until: r.get(8)?,
        last_error: r.get(9)?,
        detail: r.get(10)?,
        payload: r.get(11)?,
    })
}

impl LibraryStore {
    pub fn subscribe_changes(&self) -> Receiver<String> {
        let (tx, rx) = channel();
        self.listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(tx);
        rx
    }

    fn announce(&self, key: &str) {
        let mut l = self.listeners.lock().unwrap_or_else(|e| e.into_inner());
        l.retain(|tx| tx.send(key.to_string()).is_ok());
    }

    pub fn work_push(
        &self,
        source: &str,
        key: &str,
        kind: &str,
        priority: i64,
        payload: &str,
        now: i64,
    ) -> Result<bool> {
        self.db.write(|t| {
            let added = t.execute(
                "INSERT OR IGNORE INTO work (source, key, kind, priority, payload, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![source, key, kind, priority, payload, now],
            )?;
            if added == 0 {
                t.execute(
                    "UPDATE work SET payload = ?3 WHERE source = ?1 AND key = ?2 AND payload = '' AND ?3 != ''",
                    params![source, key, payload],
                )?;
                t.execute(
                    "UPDATE work SET priority = MAX(priority, ?3) WHERE source = ?1 AND key = ?2 AND state = 'pending'",
                    params![source, key, priority],
                )?;
            }
            Ok(added > 0)
        })
    }

    pub fn work_push_many(
        &self,
        source: &str,
        rows: &[(String, String)],
        kind: &str,
        priority: i64,
        now: i64,
    ) -> Result<usize> {
        self.db.write(|t| {
            let mut n = 0;
            let mut s = t.prepare(
                "INSERT OR IGNORE INTO work (source, key, kind, priority, payload, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            )?;
            for (key, payload) in rows {
                n += s.execute(params![source, key, kind, priority, payload, now])?;
            }
            Ok(n)
        })
    }

    pub fn work_boost(&self, source: &str, keys: &[String], priority: i64) -> Result<usize> {
        self.db.write(|t| {
            let mut n = 0;
            for key in keys {
                n += t.execute(
                    "UPDATE work SET priority = ?3 WHERE source = ?1 AND key = ?2 AND state = 'pending' AND priority < ?3",
                    params![source, key, priority],
                )?;
            }
            Ok(n)
        })
    }

    pub fn work_lease(
        &self,
        sources: &[String],
        now: i64,
        lease_secs: i64,
    ) -> Result<Option<WorkRow>> {
        if sources.is_empty() {
            return Ok(None);
        }
        self.db.write(|t| {
            let marks = vec!["?"; sources.len()].join(",");
            let sql = format!(
                "SELECT {COLUMNS} FROM work
                 WHERE source IN ({marks})
                   AND (payload != '' OR kind = 'logo')
                   AND ((state = 'pending' AND next_try_at <= ?) OR (state = 'leased' AND lease_until <= ?))
                 ORDER BY priority DESC, id LIMIT 1"
            );
            let mut args: Vec<rusqlite::types::Value> =
                sources.iter().map(|s| s.clone().into()).collect();
            args.push(now.into());
            args.push(now.into());
            let row = t
                .query_row(&sql, params_from_iter(args), row_of)
                .optional()?;
            let Some(mut row) = row else { return Ok(None) };
            t.execute(
                "UPDATE work SET state = 'leased', lease_until = ?1, attempts = attempts + 1, updated_at = ?2 WHERE id = ?3",
                params![now + lease_secs, now, row.id],
            )?;
            row.state = WorkState::Leased;
            row.lease_until = now + lease_secs;
            row.attempts += 1;
            Ok(Some(row))
        })
    }

    pub fn work_sources(&self) -> Vec<String> {
        self.db
            .read(|c| {
                let mut s = c.prepare(
                    "SELECT DISTINCT source FROM work WHERE state IN ('pending', 'leased') ORDER BY source",
                )?;
                let rows = s.query_map([], |r| r.get(0))?;
                rows.collect()
            })
            .unwrap_or_default()
    }

    pub fn work_release_leases(&self, now: i64) -> Result<usize> {
        self.db.write(|t| {
            t.execute(
                "UPDATE work SET state = 'pending', lease_until = 0, updated_at = ?1 WHERE state = 'leased'",
                [now],
            )
        })
    }

    pub fn work_next_due(&self, sources: &[String]) -> Option<i64> {
        if sources.is_empty() {
            return None;
        }
        self.db
            .read(|c| {
                let marks = vec!["?"; sources.len()].join(",");
                let sql = format!(
                    "SELECT MIN(CASE WHEN state = 'pending' THEN next_try_at ELSE lease_until END) FROM work
                     WHERE source IN ({marks}) AND state IN ('pending', 'leased')"
                );
                c.query_row(&sql, params_from_iter(sources.iter()), |r| {
                    r.get::<_, Option<i64>>(0)
                })
            })
            .ok()
            .flatten()
    }

    pub fn work_done(&self, id: i64, detail: &str, now: i64) -> Result<()> {
        self.finish(id, WorkState::Done, "", detail, now)
    }

    pub fn work_skip(&self, id: i64, reason: &str, detail: &str, now: i64) -> Result<()> {
        self.finish(id, WorkState::Skipped, reason, detail, now)
    }

    pub fn work_fail(&self, id: i64, error: &str, now: i64) -> Result<()> {
        self.finish(id, WorkState::Failed, error, "", now)
    }

    fn finish(&self, id: i64, state: WorkState, error: &str, detail: &str, now: i64) -> Result<()> {
        let key = self.db.write(|t| {
            t.execute(
                "UPDATE work SET state = ?1, last_error = ?2, detail = ?3, lease_until = 0, updated_at = ?4 WHERE id = ?5",
                params![state.key(), error, detail, now, id],
            )?;
            t.query_row("SELECT key FROM work WHERE id = ?1", [id], |r| r.get::<_, String>(0))
                .optional()
        })?;
        if let Some(key) = key {
            self.announce(&key);
        }
        Ok(())
    }

    pub fn work_retry(&self, id: i64, error: &str, next_try_at: i64, now: i64) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "UPDATE work SET state = 'pending', last_error = ?1, next_try_at = ?2, lease_until = 0, updated_at = ?3 WHERE id = ?4",
                params![error, next_try_at, now, id],
            )
            .map(|_| ())
        })
    }

    pub fn work_park(&self, id: i64, next_try_at: i64, now: i64) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "UPDATE work SET state = 'pending', attempts = MAX(attempts - 1, 0), next_try_at = ?1, lease_until = 0, updated_at = ?2 WHERE id = ?3",
                params![next_try_at, now, id],
            )
            .map(|_| ())
        })
    }

    pub fn work_retry_failed(&self, now: i64) -> Result<usize> {
        self.db.write(|t| {
            t.execute(
                "UPDATE work SET state = 'pending', attempts = 0, next_try_at = 0, last_error = '', updated_at = ?1 WHERE state = 'failed'",
                [now],
            )
        })
    }

    pub fn work_get(&self, source: &str, key: &str) -> Option<WorkRow> {
        self.db
            .read(|c| {
                c.query_row(
                    &format!("SELECT {COLUMNS} FROM work WHERE source = ?1 AND key = ?2"),
                    params![source, key],
                    row_of,
                )
                .optional()
            })
            .ok()
            .flatten()
    }

    pub fn work_rows(&self, state: WorkState) -> Vec<WorkRow> {
        self.db
            .read(|c| {
                let mut s = c.prepare(&format!(
                    "SELECT {COLUMNS} FROM work WHERE state = ?1 ORDER BY priority DESC, id"
                ))?;
                let rows = s.query_map([state.key()], row_of)?;
                rows.collect()
            })
            .unwrap_or_default()
    }

    pub fn work_counts(&self) -> WorkCounts {
        self.db
            .read(|c| {
                let mut s = c.prepare("SELECT state, COUNT(*) FROM work GROUP BY state")?;
                let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
                let mut out = WorkCounts::default();
                for row in rows {
                    let (state, n) = row?;
                    let n = n as usize;
                    match WorkState::parse(&state) {
                        WorkState::Pending => out.pending = n,
                        WorkState::Leased => out.leased = n,
                        WorkState::Done => out.done = n,
                        WorkState::Failed => out.failed = n,
                        WorkState::Skipped => out.skipped = n,
                    }
                }
                Ok(out)
            })
            .unwrap_or_default()
    }

    pub fn queue_len(&self) -> usize {
        self.work_counts().open()
    }

    pub fn budget_used(&self, service: &str, day: i64) -> u32 {
        self.db
            .read(|c| {
                c.query_row(
                    "SELECT used FROM budget WHERE service = ?1 AND day = ?2",
                    params![service, day],
                    |r| r.get::<_, i64>(0),
                )
                .optional()
            })
            .ok()
            .flatten()
            .unwrap_or(0) as u32
    }

    pub fn budget_add(&self, service: &str, day: i64, n: u32) -> Result<()> {
        self.db.write(|t| {
            t.execute(
                "INSERT INTO budget (service, day, used) VALUES (?1, ?2, ?3)
                 ON CONFLICT (service, day) DO UPDATE SET used = used + ?3",
                params![service, day, n as i64],
            )?;
            t.execute("DELETE FROM budget WHERE day < ?1 - 30", [day]).map(|_| ())
        })
    }
}
