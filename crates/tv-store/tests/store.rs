use std::io::BufRead;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tv_store::{BookRow, ConfigStore, LibraryStore, ProviderRecord, ServiceRow};

fn book(generation: usize) -> BookRow {
    BookRow {
        services: (0..200)
            .map(|i| ServiceRow {
                key: format!("k{i}"),
                name: format!("gen{generation}"),
                number: i,
                kind: "Tv".into(),
                pids: "[]".into(),
                ..ServiceRow::default()
            })
            .collect(),
        ..BookRow::default()
    }
}

#[test]
fn child_writer() {
    let Ok(dir) = std::env::var("TVB_CHILD_DIR") else {
        return;
    };
    let lib = LibraryStore::open(Path::new(&dir)).unwrap();
    let mut g = 0;
    loop {
        lib.save_book("sat", &book(g)).unwrap();
        println!("wrote {g}");
        g += 1;
    }
}

#[test]
fn a_kill_nine_during_writes_leaves_a_consistent_book() {
    let dir = tempfile::tempdir().unwrap();
    for round in 0..5 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_writer", "--nocapture", "--test-threads=1"])
            .env("TVB_CHILD_DIR", dir.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(300 + round * 70));
        child.kill().unwrap();
        child.wait().unwrap();
        let lib = LibraryStore::open(dir.path()).unwrap();
        assert_eq!(lib.integrity().unwrap(), "ok");
        let rows = lib.book("sat").services;
        if !rows.is_empty() {
            assert_eq!(rows.len(), 200, "round {round}: a partial book survived");
            let first = rows[0].name.clone();
            assert!(rows.iter().all(|r| r.name == first), "round {round}: mixed generations");
        }
    }
}

fn guide_events(transponders: usize) -> Vec<tv_store::EventRow> {
    (0..transponders)
        .flat_map(|t| {
            (0..50).map(move |i| tv_store::EventRow {
                service_id: (t * 10 + i % 5) as u16,
                start: (t * 100_000 + i * 3600) as i64,
                stop: (t * 100_000 + i * 3600 + 1800) as i64,
                title: format!("t{t}"),
                ..tv_store::EventRow::default()
            })
        })
        .collect()
}

#[test]
fn child_guide_writer() {
    let Ok(dir) = std::env::var("TVB_CHILD_DIR") else {
        return;
    };
    let lib = LibraryStore::open(Path::new(&dir)).unwrap();
    let mut visited: Vec<String> = Vec::new();
    for t in 1..60 {
        lib.save_guide("sat", t as i64, &guide_events(t)).unwrap();
        println!("guide {t}");
        visited.push(format!("t{}", t - 1));
        lib.save_guide_state("sat", &visited.join(",")).unwrap();
        println!("state {t}");
    }
}

fn drop_service_columns_added_by_a_later_migration(dir: &Path) {
    let conn = rusqlite::Connection::open(dir.join(tv_store::library::FILE)).unwrap();
    for column in ["provider_name", "bouquets", "lcn", "hd"] {
        conn.execute_batch(&format!("ALTER TABLE services DROP COLUMN {column}"))
            .unwrap();
    }
}

#[test]
fn a_library_that_skipped_a_column_migration_still_reads_its_services() {
    let dir = tempfile::tempdir().unwrap();
    let lib = LibraryStore::open(dir.path()).unwrap();
    lib.save_book("sat", &book(0)).unwrap();
    let latest = lib.latest();
    drop(lib);
    drop_service_columns_added_by_a_later_migration(dir.path());
    let lib = LibraryStore::open(dir.path()).unwrap();
    assert_eq!(lib.schema().unwrap(), latest);
    assert_eq!(lib.book("sat").services.len(), 200);
    lib.save_book("sat", &book(1)).unwrap();
    assert_eq!(lib.book("sat").services.len(), 200);
}

#[test]
fn a_kill_nine_during_guide_writes_keeps_every_finished_transponder() {
    for (round, kill_at) in ["state 2", "guide 1", "state 5", "guide 3", "state 1"]
        .into_iter()
        .enumerate()
    {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_guide_writer", "--nocapture", "--test-threads=1"])
            .env("TVB_CHILD_DIR", dir.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let reached = std::io::BufReader::new(child.stdout.take().unwrap())
            .lines()
            .any(|l| l.unwrap().ends_with(kill_at));
        assert!(reached, "round {round}: the writer never reached {kill_at}");
        child.kill().unwrap();
        child.wait().unwrap();
        let lib = LibraryStore::open(dir.path()).unwrap();
        assert_eq!(lib.integrity().unwrap(), "ok");
        let (_, events) = lib.guide("sat");
        assert_eq!(events.len() % 50, 0, "round {round}: {} events is a partial transponder", events.len());
        let transponders = events.len() / 50;
        for t in 0..transponders {
            let n = events.iter().filter(|e| e.title == format!("t{t}")).count();
            assert_eq!(n, 50, "round {round}: transponder {t} is incomplete");
        }
        let visited = lib
            .guide_state("sat")
            .map(|s| s.split(',').count())
            .unwrap_or(0);
        assert!(visited <= transponders, "round {round}: state says {visited} done, events hold {transponders}");
    }
}

#[test]
fn the_app_and_a_scan_write_at_once_without_a_locked_error() {
    let dir = tempfile::tempdir().unwrap();
    let config = Arc::new(ConfigStore::open(dir.path()).unwrap());
    let library = Arc::new(LibraryStore::open(dir.path()).unwrap());
    let started = Instant::now();
    let mut handles = Vec::new();
    for t in 0..4 {
        let config = config.clone();
        handles.push(std::thread::spawn(move || {
            for i in 0..60 {
                config.set_secret(&format!("t{t}-{i}"), "x").unwrap();
                config
                    .replace_providers(&[ProviderRecord {
                        id: format!("p{t}"),
                        kind: "local_folder".into(),
                        enabled: true,
                        ..ProviderRecord::default()
                    }])
                    .unwrap();
            }
        }));
    }
    for t in 0..4 {
        let library = library.clone();
        handles.push(std::thread::spawn(move || {
            for g in 0..30 {
                library.save_book(&format!("sat{t}"), &book(g)).unwrap();
                let _ = library.book(&format!("sat{t}"));
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let stats = tv_store::write_stats();
    println!(
        "writes {} total wait {:?} worst wait {:?} wall {:?}",
        stats.writes,
        stats.waited,
        stats.worst,
        started.elapsed()
    );
    assert_eq!(config.secret_references().unwrap().len(), 240);
    assert!(stats.writes >= 4 * 60 * 2 + 4 * 30, "{stats:?}");
    assert!(stats.worst < tv_store::BUSY_TIMEOUT, "a write waited the whole busy timeout: {stats:?}");
}

#[test]
fn a_second_process_writing_the_same_files_waits_instead_of_failing() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_writer", "--nocapture", "--test-threads=1"])
        .env("TVB_CHILD_DIR", dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let lib = LibraryStore::open(dir.path()).unwrap();
    for g in 0..20 {
        lib.save_book("other", &book(g)).unwrap();
    }
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn clear_cache_empties_the_library_and_never_touches_the_config() {
    let dir = tempfile::tempdir().unwrap();
    let config = ConfigStore::open(dir.path()).unwrap();
    config.set_secret("jf", "u:t").unwrap();
    config.set_favourite("sat", "k1", true).unwrap();
    config.set_override("tmdb", "movie:1", "603").unwrap();
    config
        .set_setting_raw("subtitles", "{\"plate\":false}")
        .unwrap();
    let before = std::fs::read(dir.path().join("config.db")).unwrap();
    let library = LibraryStore::open(dir.path()).unwrap();
    library.save_book("sat", &book(1)).unwrap();
    library.put_entry("tmdb", "details", "603", "{}", 3600, 100).unwrap();
    library.work_push("folder", "603", "movie", 50, "", 100).unwrap();
    library.poster_touch("p1", 10, 100).unwrap();
    library.clear().unwrap();
    assert!(library.counts().unwrap().values().all(|n| *n == 0));
    let after = std::fs::read(dir.path().join("config.db")).unwrap();
    assert_eq!(before, after);
    assert_eq!(config.secret("jf").as_deref(), Some("u:t"));
    assert_eq!(config.favourites("sat"), vec!["k1".to_string()]);
    assert_eq!(config.override_of("tmdb", "movie:1").as_deref(), Some("603"));
}

#[test]
fn the_guide_state_survives_reopen_and_clear_cache_empties_it_and_the_events() {
    let dir = tempfile::tempdir().unwrap();
    let lib = LibraryStore::open(dir.path()).unwrap();
    assert_eq!(lib.guide_state("sat"), None);
    lib.save_guide_state("sat", "{\"visited\":[\"a\"]}").unwrap();
    lib.save_guide(
        "sat",
        5,
        &[tv_store::EventRow {
            service_id: 1,
            start: 10,
            stop: 20,
            title: "T".into(),
            ..Default::default()
        }],
    )
    .unwrap();
    drop(lib);
    let lib = LibraryStore::open(dir.path()).unwrap();
    assert_eq!(lib.guide_state("sat").as_deref(), Some("{\"visited\":[\"a\"]}"));
    assert_eq!(lib.guide("sat").1.len(), 1);
    lib.clear().unwrap();
    assert_eq!(lib.guide_state("sat"), None);
    assert!(lib.guide("sat").1.is_empty());
}

#[test]
fn the_metadata_store_expires_and_leases_jobs() {
    let dir = tempfile::tempdir().unwrap();
    let lib = LibraryStore::open(dir.path()).unwrap();
    lib.put_entry("tmdb", "details", "1", "{\"a\":1}", 100, 1000).unwrap();
    let e = lib.get_entry("tmdb", "details", "1").unwrap();
    assert!(e.fresh(1050) && !e.fresh(1100));
    assert_eq!(lib.expire_entries(1099).unwrap(), 0);
    assert_eq!(lib.expire_entries(1100).unwrap(), 1);
    assert!(lib.get_entry("tmdb", "details", "1").is_none());
    assert!(lib.work_push("s", "a", "movie", 10, "{}", 10).unwrap());
    assert!(!lib.work_push("s", "a", "movie", 10, "{}", 10).unwrap());
    lib.work_push("s", "b", "movie", 10, "{}", 11).unwrap();
    let sources = vec!["s".to_string()];
    let first = lib.work_lease(&sources, 20, 60).unwrap().unwrap();
    assert_eq!(first.key, "a");
    let second = lib.work_lease(&sources, 21, 60).unwrap().unwrap();
    assert_eq!(second.key, "b");
    assert!(lib.work_lease(&sources, 22, 60).unwrap().is_none());
    let again = lib.work_lease(&sources, 81, 60).unwrap().unwrap();
    assert_eq!((again.key.as_str(), again.attempts), ("a", 2));
    lib.work_done(again.id, "", 82).unwrap();
    assert_eq!(lib.queue_len(), 1);
}

#[test]
fn work_rows_survive_reopen_and_clear_cache_requeues_them_and_keeps_config() {
    let dir = tempfile::tempdir().unwrap();
    let config = ConfigStore::open(dir.path()).unwrap();
    config.set_override("metadata", "s:1", "tmdb:movie:5").unwrap();
    let lib = LibraryStore::open(dir.path()).unwrap();
    lib.work_push("s", "a", "movie", 50, "{}", 10).unwrap();
    let row = lib.work_lease(&["s".to_string()], 20, 60).unwrap().unwrap();
    lib.work_done(row.id, "tmdb:movie:5", 21).unwrap();
    drop(lib);
    let lib = LibraryStore::open(dir.path()).unwrap();
    assert_eq!(lib.work_counts().done, 1);
    lib.put_entry("tmdb", "meta", "movie:5", "{}", 100, 10).unwrap();
    lib.clear_metadata().unwrap();
    assert!(lib.get_entry("tmdb", "meta", "movie:5").is_none());
    assert_eq!(lib.work_counts().pending, 1);
    assert_eq!(config.override_of("metadata", "s:1").as_deref(), Some("tmdb:movie:5"));
}

#[test]
fn a_setting_that_is_not_declared_is_refused_and_defaults_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let config = ConfigStore::open(dir.path()).unwrap();
    assert!(config.set_setting_raw("made_up", "1").is_err());
    assert_eq!(config.setting_value("scroll_anchor").unwrap(), "0.38");
    assert!(config.setting_value("made_up").is_err());
    assert!(config.setting(&tv_store::settings::KEY_HINTS));
    config.set_setting(&tv_store::settings::KEY_HINTS, &false).unwrap();
    assert!(!config.setting(&tv_store::settings::KEY_HINTS));
    let rx = config.subscribe();
    config.set_setting(&tv_store::settings::RENDER_SCALE, &Some(0.5)).unwrap();
    assert_eq!(rx.try_recv().unwrap(), "render_scale");
}

#[test]
fn the_metadata_cache_survives_an_upgrade_from_every_older_schema_that_has_it() {
    for schema in 0..=tv_store::LIBRARY_SCHEMA {
        let dir = tempfile::tempdir().unwrap();
        let old = LibraryStore::open_at(dir.path(), schema).unwrap();
        let has_table = schema >= 2;
        if has_table {
            old.put_entry("tmdb", "meta", "movie:1", "{}", 3600, 1000).unwrap();
        }
        drop(old);
        let now = LibraryStore::open(dir.path()).unwrap();
        assert_eq!(now.schema().unwrap(), tv_store::LIBRARY_SCHEMA);
        if has_table {
            assert!(now.get_entry("tmdb", "meta", "movie:1").is_some(), "schema {schema}");
            assert!(now.metadata_bytes() > 0, "schema {schema}");
        }
        now.clear_metadata().unwrap();
        assert_eq!(now.metadata_bytes(), 0);
        assert!(now.get_entry("tmdb", "meta", "movie:1").is_none());
    }
}

fn satellite_rows() -> (BookRow, Vec<tv_store::EventRow>) {
    let mut b = book(3);
    for (i, s) in b.services.iter_mut().enumerate() {
        s.lcn = Some(100 + i as u32);
        s.bouquets = "[\"Entertainment\"]".into();
        s.provider_name = "Sky".into();
    }
    let events = (0..5)
        .map(|i| tv_store::EventRow {
            service_id: 1,
            start: 1000 + i * 100,
            stop: 1100 + i * 100,
            title: format!("Show {i}"),
            crid_series: format!("crid://x/{i}"),
            crid_episode: "crid://x/e".into(),
            ..tv_store::EventRow::default()
        })
        .collect();
    (b, events)
}

#[test]
fn a_database_at_the_satellite_schema_upgrades_keeping_every_row_and_moves_old_queue_rows() {
    let before = tv_store::LIBRARY_SCHEMA - 1;
    let dir = tempfile::tempdir().unwrap();
    let old = LibraryStore::open_at(dir.path(), before).unwrap();
    assert_eq!(old.schema().unwrap(), before);
    let (b, events) = satellite_rows();
    old.save_book("sat", &b).unwrap();
    old.save_guide("sat", 500, &events).unwrap();
    old.put_entry("tmdb", "meta", "movie:1", "{}", 100, 10).unwrap();
    drop(old);
    let conn = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
    conn.execute(
        "INSERT INTO queue (kind, key, payload, created_at) VALUES ('enrich', 'folder:a', 'folder', 5)",
        [],
    )
    .unwrap();
    drop(conn);
    let now = LibraryStore::open(dir.path()).unwrap();
    assert_eq!(now.schema().unwrap(), tv_store::LIBRARY_SCHEMA);
    let got = now.book("sat");
    assert_eq!(got.services.len(), 200);
    assert_eq!(got.services[7].lcn, Some(107));
    assert_eq!(got.services[7].bouquets, "[\"Entertainment\"]");
    let (fetched, got_events) = now.guide("sat");
    assert_eq!(fetched, 500);
    assert_eq!(got_events.len(), 5);
    assert_eq!(got_events[2].crid_series, "crid://x/2");
    assert!(now.get_entry("tmdb", "meta", "movie:1").is_some());
    let row = now.work_get("folder", "folder:a").unwrap();
    assert_eq!(row.state, tv_store::WorkState::Pending);
    let conn = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
    let gone = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'queue'", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(gone, 0);
}

#[test]
fn a_fresh_library_reaches_the_latest_schema_with_the_work_tables() {
    let dir = tempfile::tempdir().unwrap();
    let lib = LibraryStore::open(dir.path()).unwrap();
    assert_eq!(lib.schema().unwrap(), tv_store::LIBRARY_SCHEMA);
    assert_eq!(lib.work_counts().total(), 0);
    assert_eq!(lib.budget_used("tmdb", 1), 0);
}

#[test]
fn old_schema_files_upgrade_in_place_and_keep_their_rows() {
    for schema in 0..=tv_store::LIBRARY_SCHEMA {
        let dir = tempfile::tempdir().unwrap();
        let old = LibraryStore::open_at(dir.path(), schema).unwrap();
        assert_eq!(old.schema().unwrap(), schema);
        if schema >= 4 {
            old.save_book("sat", &book(7)).unwrap();
        }
        let now = LibraryStore::open(dir.path()).unwrap();
        assert_eq!(now.schema().unwrap(), tv_store::LIBRARY_SCHEMA);
        if schema >= 4 {
            assert_eq!(now.book("sat").services.len(), 200);
        }
    }
    for schema in 0..=tv_store::CONFIG_SCHEMA {
        let dir = tempfile::tempdir().unwrap();
        let old = ConfigStore::open_at(dir.path(), schema).unwrap();
        assert_eq!(old.check().unwrap().schema, schema);
        let now = ConfigStore::open(dir.path()).unwrap();
        assert_eq!(now.check().unwrap().schema, tv_store::CONFIG_SCHEMA);
    }
}

#[test]
fn no_sql_text_lives_outside_the_store_crate() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut offenders = Vec::new();
    for krate in std::fs::read_dir(crates).unwrap().flatten() {
        if krate.file_name() == "tv-store" {
            continue;
        }
        walk(&krate.path(), &mut offenders);
    }
    assert!(offenders.is_empty(), "SQL outside tv-store: {offenders:?}");
}

fn walk(dir: &Path, offenders: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target" || n == "fixtures") {
                continue;
            }
            walk(&p, offenders);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            let needles = ["SELECT ", "INSERT INTO", "CREATE TABLE", "DELETE FROM", "PRAGMA ", "rusqlite"];
            for n in needles {
                if text.contains(n) {
                    offenders.push(format!("{} ({n})", p.display()));
                    break;
                }
            }
        }
    }
}
