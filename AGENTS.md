# Contributor notes for agents

## Where each job lives (search here before writing anything)

| Job | Owner | Not here |
|---|---|---|
| Everything about playing media: the negotiation (reading GPU, decoder, display and sink capabilities, planning the route), demux, decode (FFmpeg and hwmedia), deinterlacing, colour, HDR and tone map, the renderer and its pacing, frame queue and A/V sync, audio decode, routing, passthrough and output, subtitles, radio, zap stages, playback metrics and failure reasons, the webOS presented path | lumina-video-core | tvbench only lists media, hands lumina the item, the surface and the user's preferences, and draws lumina's output, controls and info panel |
| Hardware decoders (NVDEC, VA-API, V4L2, webOS NDL, Android, Apple), their capabilities | hwmedia | no backend code in tvbench |
| Widgets, layout, scroll and anchor, focus, Back, key maps, router, keyboard, text input, dialogs, toasts, settings screen, theme | glass_bench | no private copy in a tvbench view |
| Screens, providers (Jellyfin, SAT>IP, DLNA, HDHomeRun), guide, metadata, stored settings, the OS feature, packaging | tvbench | |

A gap in a crate above is fixed in that crate (a worktree of its repo, additive, red test first), then tvbench repins. Report the dependency branch and head.

## Playback runs on real devices, so negotiate

- Playback must work on a device nobody has seen. lumina negotiates it: it reads the GPU features, display, audio sink and decoders at run time and chooses a route, hardware first and software as the fallback. tvbench hands lumina only what the app owns (the surface and output, the user's settings) and shows lumina's plan and its rejected alternatives. Never hardcode a format, rate, buffer, bit depth, refresh rate or decoder in either.
- Test the plan over a generated matrix of the capability space (features present and absent, narrow and unknown ranges, SDR and HDR displays, no hardware decoder), not a few known devices. lavapipe and a null sink offer everything, so mask features to test their absence. Every cell needs a playable route or a clear refusal with the reason.
- Reproduce a user's playback report on the device they named (the Pi and the TV are shared: take the lease with `~/.agents/bin/tv-lock`), and read the file they played (codec, bit depth, colour, HDR, audio tracks) before deciding what it is.

## Rules

- **Every component, helper, row painter, scroller, key map, dialog, keyboard, parser and constant exists once.** Before writing a new one, search the repo, the pinned dependencies we own (glass_bench, lumina-video, hwmedia) and [docs/ui-audit.md](docs/ui-audit.md). If it exists, use it, and change it if it is not enough. If it lives in a dependency we own, change the dependency, additively. A second copy is a defect, whatever the reason. A bug is fixed in the one definition; a bug found in a copy means the copy is deleted, not patched. Run `scripts/check-duplicates.sh --changed` before every commit: it blocks new clones and new functions in an existing role. The tool is the shared `dupcheck` from glass_bench, never a copy in this repo. See [docs/duplicates.md](docs/duplicates.md).
- **Fixing a bug**: find the class, cover it through a registry, fix every member in the same change, never relax a shared check. Details and the report format in [docs/bug-fixes.md](docs/bug-fixes.md).
- No new docs files. A short README for humans is the only doc by default. Facts go in names, types and tests; reasoning and measurements go in your report. Keep an existing doc line true if your change makes it false. Run `scripts/check-docs.sh` if you touched a doc.
- Run tests with `cargo nextest run -p tv-app` (or `scripts/ci-local --fast` for the quick loop, `scripts/ci-local` for everything), never `cargo test -- --test-threads=1`. The whole run stays under 10 minutes and each test under 1 minute: a change that makes the suite slower is a failure of that change. A new test file needs one `mod` line in a group file under `tests/groups/`. See [docs/testing.md](docs/testing.md).
- Tests never touch the real config directory. `tv_store::paths::config_dir` (used by `tv_app::config` and the tuner book) gives the process its own temp directory (`tvbench-test-config-<pid>` under the temp dir) instead of falling back to `~/.config/tvbench` when it runs inside a test binary (`cfg(test)`, or any process started by cargo, or `TVBENCH_REFUSE_REAL_CONFIG=1`) and `TVBENCH_CONFIG_DIR` is not set. Tests set `TVBENCH_CONFIG_DIR`, `override_config_dir_on_this_thread` or `book::set_dir` to a temp directory. `TVBENCH_ALLOW_REAL_CONFIG=1` lets a deliberate `cargo run` use the real directory.
- Before any UI work, load the frontend design skill and read [docs/ui-guide.md](docs/ui-guide.md) (module map, checklist, how to add a screen and a Settings row, the lint rules). [docs/ui-audit.md](docs/ui-audit.md) lists where each shared UI concern lives and the glass_bench gaps still open. Generic UI parts (scroll, focus, Back, key maps, gestures, text input, settings row kinds) belong in glass_bench, never as a private copy in a tvbench view. Read glass_bench `docs/parts.md` in the pinned rev before writing a part.
- Each screen is a module directory `crates/tv-app/src/view_*/`; keep every view file under 600 lines. Settings rows come from `settings_registry.rs` and are drawn by the glass_bench `SettingsScreen` (`view_settings/model.rs` builds its model); every stored setting is a `tv_store::settings` key with a restart test in `crates/tv-app/tests/stored_settings.rs`.
- Run `scripts/ci-local --fast` before you commit: it runs the docs check, `scripts/check-ui-rules.sh` and the fast tests.
- OS management code lives behind the `os` feature, never in always on code. Read [docs/os-feature.md](docs/os-feature.md) before adding anything that touches network setup, OS updates, reboot, CEC, display modes or the DRM launcher.
- Opening `library.db` or `config.db` before a migration keeps one `<name>.pre-migration` copy, replaced on the next migration.
- New code logs through the `log` crate macros (`log::info!` and friends), never `println!` or `eprintln!`; only CLI command output prints. Levels and redaction rules are in `docs/logging.md`.
