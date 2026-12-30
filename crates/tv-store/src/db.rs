use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant, SystemTime};

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};

pub type Result<T> = std::result::Result<T, String>;

pub const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

static WRITE_LOCK: Mutex<()> = Mutex::new(());
static BUSY_NANOS: AtomicU64 = AtomicU64::new(0);
static WRITES: AtomicU64 = AtomicU64::new(0);
static WORST_NANOS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WriteStats {
    pub writes: u64,
    pub waited: Duration,
    pub worst: Duration,
}

pub fn write_stats() -> WriteStats {
    WriteStats {
        writes: WRITES.load(Ordering::Relaxed),
        waited: Duration::from_nanos(BUSY_NANOS.load(Ordering::Relaxed)),
        worst: Duration::from_nanos(WORST_NANOS.load(Ordering::Relaxed)),
    }
}

pub(crate) fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

struct Kept {
    born: Option<SystemTime>,
    conn: Connection,
}

fn born(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.created()).ok()
}

#[derive(Clone)]
pub(crate) struct Db {
    kept: Arc<Mutex<Option<Kept>>>,
    path: PathBuf,
    full_sync: bool,
    migrations: &'static [&'static str],
}

impl Db {
    pub(crate) fn open(
        path: &Path,
        full_sync: bool,
        migrations: &'static [&'static str],
        upto: usize,
    ) -> Result<Db> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        }
        create_private(path)?;
        let db = Db {
            kept: Arc::default(),
            path: path.to_path_buf(),
            full_sync,
            migrations,
        };
        let conn = db.raw()?;
        db.migrate(&conn, upto.min(migrations.len()))
            .inspect_err(|e| log::error!("{}: {e}", file_label(path)))?;
        log::info!(
            "opened {} at schema {}",
            file_label(path),
            version_of(&conn).unwrap_or(0)
        );
        Ok(db)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    fn raw(&self) -> Result<Connection> {
        let conn = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| format!("Cannot open {}: {e}", self.path.display()))?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(err)?;
        let _: String = conn
            .pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))
            .map_err(err)?;
        conn.pragma_update(
            None,
            "synchronous",
            if self.full_sync { "FULL" } else { "NORMAL" },
        )
        .map_err(err)?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(err)?;
        Ok(conn)
    }

    fn migrate(&self, conn: &Connection, upto: usize) -> Result<()> {
        let have = version_of(conn)?;
        if have > self.migrations.len() {
            return Err(format!(
                "{} was written by a newer tvbench (schema {have}, this build knows {})",
                self.path.display(),
                self.migrations.len()
            ));
        }
        if have >= upto {
            return self.add_missing_columns(conn, upto);
        }
        let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if have > 0 {
            self.keep_pre_migration_copy(conn)?;
        }
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(err)?;
        let have = version_of(&tx)?;
        for (i, sql) in self.migrations.iter().enumerate().take(upto).skip(have) {
            tx.execute_batch(sql)
                .map_err(|e| format!("migration {} failed: {e}", i + 1))?;
        }
        tx.pragma_update(None, "user_version", upto as i64)
            .map_err(err)?;
        if tx
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='meta'",
                [],
                |_| Ok(()),
            )
            .is_ok()
        {
            tx.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('schema_version', ?1)",
                [upto.to_string()],
            )
            .map_err(err)?;
        }
        tx.commit().map_err(err)?;
        log::info!(
            "migrated {} from schema {have} to {upto}{}",
            file_label(&self.path),
            if have > 0 {
                ", previous copy kept as .pre-migration"
            } else {
                ""
            }
        );
        Ok(())
    }

    fn add_missing_columns(&self, conn: &Connection, upto: usize) -> Result<()> {
        let missing: Vec<String> = self
            .migrations
            .iter()
            .take(upto)
            .flat_map(|sql| added_columns(sql))
            .filter(|(table, column, _)| !has_column(conn, table, column))
            .map(|(_, _, statement)| statement)
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        log::warn!(
            "{} lacks columns its schema version promises, adding: {}",
            file_label(&self.path),
            missing.join(" ")
        );
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(err)?;
        for statement in &missing {
            tx.execute_batch(statement)
                .map_err(|e| format!("Cannot repair {}: {e}", self.path.display()))?;
        }
        tx.commit().map_err(err)
    }

    fn keep_pre_migration_copy(&self, conn: &Connection) -> Result<()> {
        let mut target = self.path.clone().into_os_string();
        target.push(".pre-migration");
        let target = PathBuf::from(target);
        let mut partial = target.clone().into_os_string();
        partial.push(".partial");
        let partial = PathBuf::from(partial);
        let _ = fs::remove_file(&partial);
        conn.execute("VACUUM INTO ?1", [partial.to_string_lossy().as_ref()])
            .map_err(|e| {
                format!(
                    "Cannot back up {} before migrating: {e}",
                    self.path.display()
                )
            })?;
        fs::rename(&partial, &target).map_err(|e| format!("Cannot keep {}: {e}", target.display()))
    }

    pub(crate) fn read<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T> {
        self.connected(|conn| f(conn).map_err(err))
    }

    fn connected<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut slot = match self.kept.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return f(&self.raw()?),
        };
        let on_disk = born(&self.path);
        let kept = match slot.take() {
            Some(kept) if on_disk.is_some() && on_disk == kept.born => kept,
            _ => {
                let conn = self.raw()?;
                Kept {
                    born: born(&self.path),
                    conn,
                }
            }
        };
        f(&slot.insert(kept).conn)
    }

    pub(crate) fn write<T>(
        &self,
        f: impl FnOnce(&Transaction) -> rusqlite::Result<T>,
    ) -> Result<T> {
        let started = Instant::now();
        let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.connected(|conn| {
            let tx =
                Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(err)?;
            let waited = started.elapsed().as_nanos() as u64;
            BUSY_NANOS.fetch_add(waited, Ordering::Relaxed);
            WORST_NANOS.fetch_max(waited, Ordering::Relaxed);
            WRITES.fetch_add(1, Ordering::Relaxed);
            let out = f(&tx).map_err(err)?;
            tx.commit().map_err(err)?;
            Ok(out)
        })
    }

    pub(crate) fn version(&self) -> Result<usize> {
        self.read(|c| version_of(c).map_err(rusqlite::Error::InvalidParameterName))
    }

    pub(crate) fn latest(&self) -> usize {
        self.migrations.len()
    }

    pub(crate) fn size(&self) -> u64 {
        let mut total = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        for ext in ["-wal", "-shm"] {
            let mut p = self.path.clone().into_os_string();
            p.push(ext);
            total += fs::metadata(PathBuf::from(p)).map(|m| m.len()).unwrap_or(0);
        }
        total
    }
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

fn added_columns(sql: &str) -> Vec<(String, String, String)> {
    sql.split(';')
        .filter_map(|statement| {
            let words: Vec<&str> = statement.split_whitespace().collect();
            match words.as_slice() {
                ["ALTER", "TABLE", table, "ADD", "COLUMN", column, ..] => Some((
                    table.to_string(),
                    column.to_string(),
                    format!("{};", words.join(" ")),
                )),
                _ => None,
            }
        })
        .collect()
}

fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    let table_exists = conn
        .prepare(&format!("SELECT 1 FROM {table} LIMIT 0"))
        .is_ok();
    !table_exists
        || conn
            .prepare(&format!("SELECT {column} FROM {table} LIMIT 0"))
            .is_ok()
}

fn version_of(conn: &Connection) -> Result<usize> {
    conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map(|v| v as usize)
        .map_err(err)
}

#[cfg(unix)]
fn create_private(path: &Path) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map(|_| ())
        .map_err(|e| format!("Cannot create {}: {e}", path.display()))
}

#[cfg(not(unix))]
fn create_private(path: &Path) -> Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map(|_| ())
        .map_err(|e| format!("Cannot create {}: {e}", path.display()))
}

#[cfg(unix)]
pub(crate) fn private_dir(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
pub(crate) fn private_dir(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    const STEPS: &[&str] = &[
        "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL); CREATE TABLE a (x INTEGER);",
        "ALTER TABLE a ADD COLUMN y INTEGER NOT NULL DEFAULT 7;",
        "CREATE TABLE b (z TEXT);",
    ];

    fn columns(db: &Db, table: &str) -> Vec<String> {
        db.read(|c| {
            let mut s = c.prepare(&format!("PRAGMA table_info({table})"))?;
            let rows = s.query_map([], |r| r.get::<_, String>(1))?;
            rows.collect()
        })
        .unwrap()
    }

    fn mark(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("CREATE TEMP TABLE kept (x)")
    }

    fn marked(c: &Connection) -> rusqlite::Result<i64> {
        c.query_row(
            "SELECT COUNT(*) FROM temp.sqlite_master WHERE name = 'kept'",
            [],
            |r| r.get(0),
        )
    }

    #[test]
    fn reads_and_writes_reuse_one_connection() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db"), true, STEPS, STEPS.len()).unwrap();
        db.read(mark).unwrap();
        assert_eq!(db.clone().read(marked).unwrap(), 1);
        assert_eq!(db.write(|t| marked(t)).unwrap(), 1);
        assert_eq!(db.read(|_| Ok(db.read(marked))).unwrap().unwrap(), 0);
    }

    #[test]
    fn a_removed_file_is_not_served_from_a_kept_connection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Db::open(&path, true, STEPS, STEPS.len()).unwrap();
        db.read(mark).unwrap();
        if fs::remove_file(&path).is_ok() {
            assert_eq!(db.read(marked).unwrap(), 0);
        }
    }

    #[test]
    fn every_older_version_migrates_to_the_latest_and_keeps_its_rows() {
        for start in 0..=STEPS.len() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("t.db");
            let old = Db::open(&path, true, STEPS, start).unwrap();
            assert_eq!(old.version().unwrap(), start);
            if start >= 1 {
                old.write(|t| t.execute("INSERT INTO a (x) VALUES (41)", []))
                    .unwrap();
            }
            let now = Db::open(&path, true, STEPS, STEPS.len()).unwrap();
            assert_eq!(now.version().unwrap(), STEPS.len());
            assert_eq!(columns(&now, "a"), vec!["x", "y"]);
            assert_eq!(columns(&now, "b"), vec!["z"]);
            if start >= 1 {
                let y: i64 = now
                    .read(|c| c.query_row("SELECT y FROM a WHERE x = 41", [], |r| r.get(0)))
                    .unwrap();
                assert_eq!(y, 7);
            }
        }
    }

    #[test]
    fn a_database_from_the_future_is_refused_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        Db::open(&path, true, STEPS, 3).unwrap();
        let err = Db::open(&path, true, &STEPS[..2], 2).err().unwrap();
        assert!(err.contains("newer tvbench"), "{err}");
    }

    #[test]
    fn migrating_keeps_one_pre_migration_copy_of_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let copy = dir.path().join("t.db.pre-migration");
        let old = Db::open(&path, true, STEPS, 1).unwrap();
        old.write(|t| t.execute("INSERT INTO a (x) VALUES (41)", []))
            .unwrap();
        assert!(!copy.exists());
        Db::open(&path, true, STEPS, 2).unwrap();
        let first = Db::open(&copy, true, STEPS, 1).unwrap();
        assert_eq!(first.version().unwrap(), 1);
        assert_eq!(columns(&first, "a"), vec!["x"]);
        drop(first);
        Db::open(&path, true, STEPS, 3).unwrap();
        let second = Db::open(&copy, true, STEPS, 2).unwrap();
        assert_eq!(second.version().unwrap(), 2);
        let copies = fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("pre-migration")
            })
            .filter(|e| {
                !e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("-wal")
            })
            .filter(|e| {
                !e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("-shm")
            })
            .count();
        assert_eq!(copies, 1);
    }

    #[test]
    fn a_fresh_database_gets_no_copy_and_a_current_one_is_not_copied() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        Db::open(&path, true, STEPS, 3).unwrap();
        Db::open(&path, true, STEPS, 3).unwrap();
        assert!(!dir.path().join("t.db.pre-migration").exists());
    }

    #[test]
    fn a_failed_step_rolls_the_whole_upgrade_back() {
        const BAD: &[&str] = &[
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL); CREATE TABLE a (x INTEGER);",
            "CREATE TABLE c (q INTEGER); SELECT nonsense FROM nowhere;",
        ];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        Db::open(&path, true, BAD, 1).unwrap();
        assert!(Db::open(&path, true, BAD, 2).is_err());
        let db = Db {
            kept: Arc::default(),
            path,
            full_sync: true,
            migrations: BAD,
        };
        assert_eq!(db.version().unwrap(), 1);
        assert!(columns(&db, "c").is_empty());
    }
}
