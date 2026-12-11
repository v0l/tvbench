# Contributor notes for agents

- Docs describe what is true now, one topic per file. Start from `docs/README.md`.
- Never add a diary, a run table or an issue number to docs. History lives in git and the issue tracker.
- Record hardware results in `docs/status.md` only. Run `scripts/check-docs.sh` before you commit docs.
- Tests never touch the real config directory. `tv_store::paths::config_dir` (used by `tv_app::config` and the tuner book) gives the process its own temp directory (`tvbench-test-config-<pid>` under the temp dir) instead of falling back to `~/.config/tvbench` when it runs inside a test binary (`cfg(test)`, or any process started by cargo, or `TVBENCH_REFUSE_REAL_CONFIG=1`) and `TVBENCH_CONFIG_DIR` is not set. Tests set `TVBENCH_CONFIG_DIR`, `override_config_dir_on_this_thread` or `book::set_dir` to a temp directory. `TVBENCH_ALLOW_REAL_CONFIG=1` lets a deliberate `cargo run` use the real directory.
- Before any UI work, load the frontend design skill and read [docs/ui-guide.md](docs/ui-guide.md) (module map, checklist, how to add a screen and a Settings row, the lint rules). [docs/ui-audit.md](docs/ui-audit.md) lists where each shared UI concern lives and the glass_bench gaps still open. Generic UI parts (scroll, focus, Back, key maps, gestures, text input, settings row kinds) belong in glass_bench, never as a private copy in a tvbench view. Read glass_bench `docs/parts.md` in the pinned rev before writing a part.
- Each screen is a module directory `crates/tv-app/src/view_*/`; keep every view file under 600 lines. Settings rows come from `settings_registry.rs` and are painted by `settings_rows::paint_row`; every stored setting is a `tv_store::settings` key with a restart test in `crates/tv-app/tests/stored_settings.rs`.
- Run `scripts/ci-local` before you commit: it runs the docs check and `scripts/check-ui-rules.sh`.
- Opening `library.db` or `config.db` before a migration keeps one `<name>.pre-migration` copy, replaced on the next migration.
- New code logs through the `log` crate macros (`log::info!` and friends), never `println!` or `eprintln!`; only CLI command output prints. Levels and redaction rules are in `docs/logging.md`.
