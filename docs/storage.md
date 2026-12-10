# Storage

tvbench keeps its state in two SQLite files in the config directory (`~/.config/tvbench`, `/var/lib/tvbench/config` on the Pi, or `TVBENCH_CONFIG_DIR`). The directory is mode 0700 and both files are created with mode 0600.

| File | Holds | Safe to delete |
|---|---|---|
| `config.db` | providers and their options, settings of every screen, secrets, favourites, metadata match overrides, setup state | no, back it up |
| `library.db` | tuner channel books (services, scan progress, guide events), the metadata cache and its work queue, the poster index | yes, it is rebuilt |

Settings has a `Clear cache` action and the CLI has `tvbench db clear-cache`. Both empty the `library.db` tables only. `config.db` is never opened for writing by them, and a test compares its bytes before and after.

## Tables

`config.db`: `meta` (schema version, import hashes, `imported_at`), `providers`, `provider_options`, `settings` (key, value as JSON, updated_at), `secrets`, `favourites`, `overrides`, `setup`.

`library.db`: `books`, `services`, `scan_progress`, `events`, `metadata_entries` (service, kind, key, body, fetched_at, ttl_secs), `work` (source, key, kind, state, priority, attempts, next_try_at, lease_until, last_error, detail, payload), `budget` (service, day, used), `posters`.

`LibraryStore::subscribe_changes` gives a channel of item keys whose work row finished, so a view refreshes only the changed items. `Clear metadata cache` empties `metadata_entries` and puts finished work rows back to pending. It never opens `config.db`.

Secrets live in their own table and are never part of an export unless asked for. They are never logged.

## Settings keys

Every setting is a typed `Key<T>` in `tv-store/src/settings.rs`. Defaults live in one table, and a test fails when a declared key has no default. Writing a key that is not in the table is refused. `ConfigStore::subscribe` gives a channel of changed key names for the UI. The audio, subtitles and deinterlace settings are stored as one JSON value each under `audio`, `subtitles` and `deinterlace`. Render scale, scroll anchor, reduced motion, high contrast and key hints have their own keys.

## Migrations

Each database has a list of numbered migrations, embedded SQL strings in `tv-store/src/migrations.rs`. `PRAGMA user_version` holds the number applied. A start applies the missing ones in one immediate transaction and records the version in `meta`. Migrations only go forward. A database written by a newer build is refused untouched. Tests open a database at every older version, add rows, and upgrade it to the latest.

## Crate

`tv-store` uses `rusqlite` with the `bundled` feature, so the Pi image and the Debian image need no system SQLite. A cold build of the bundled library and the crate took about 38 seconds on the desktop with three jobs. It is compiled once per target dir and cached by sccache after that. The Pi image build cost has not been measured. `sqlx` is not used: it is async and slow to compile.

## Threading and durability

Every write goes through one process wide lock and one `BEGIN IMMEDIATE` transaction on a connection opened for that write. Readers open their own connections. Both files use WAL and a 10 second `busy_timeout`. `config.db` uses `synchronous=FULL`, `library.db` uses `NORMAL`. A second process (the CLI beside the app) waits on the SQLite lock instead of failing.

A crash keeps every committed transaction and discards the rest. The tuner scan saves the whole book in one small transaction after each transponder, so a kill during a scan keeps all finished transponders. A test kills a writer process with SIGKILL five times and checks the book is whole each time.

## One time import

The first start with this build reads the old files, imports them in one transaction each, renames each original to `<name>.imported` and never deletes it, and records the sha256 of every imported file in `meta`. Imported files: `providers.toml`, `credentials.json`, `audio.toml`, `subtitles.json`, `deinterlace.json`, `setup-done`, and per provider `tuner-<id>.json` and `tuner-<id>-guide.json` (into `library.db`, favourites into `config.db`). A second start finds nothing to import. A file that does not parse is copied to `<name>.bak`, left where it is, and reported in a toast. The Pi first boot restore (`providers.toml`, `credentials.json`, `setup-done` copied into the config directory) takes this same path.

`tvbench config export` and `tvbench config import` keep the plain text provider list. See [cli.md](cli.md).

## Rules

No SQL text outside `tv-store`: a test scans every other crate for it. Tests never read the live config directory. Fixtures with redacted real files are under `crates/tv-core/tests/fixtures/old_config` and `crates/tv-providers/tests/fixtures/old_config`.
