# Settings

Settings is a two pane screen. The left column lists the categories, each with an icon, a title and a one line summary of its current state (for example `System default, stereo` under Audio). The rows of the selected category sit on the right, and a help strip at the bottom shows the text of the focused row. At phone width the same layout scales down with the window, the column stays on the left.

## Code

| Part | File |
|---|---|
| Categories and rows as data | `crates/tv-app/src/settings_registry.rs` |
| Row painter, deep link paths, search | `crates/tv-app/src/settings_rows.rs` |
| The screen | `crates/tv-app/src/view_settings/`: `mod.rs` (state, focus), `prefs.rs` (`Pref`, `Settings`, labels), `values.rs` (label, value and help per row, category summaries), `actions.rs` (Select, Left and Right), `sources.rs` (the Sources card rows), `paint.rs`, `input.rs` (pointer, wheel, type to search) |
| Stored values | `tv_store::settings` keys in `config.db` |

## Registry

Rows are data in `settings_registry.rs`: a `Category { id, slug, title, icon, help, hub, sections }` holds `Section { title, rows }`, and each `Row { id, kind, visible_if }`. `visible_if` reads a `Context` (a phone remote exists, a tuner source exists, OS updates are available, a restart is pending, the display link is readable) and replaces scattered conditions. A category with no visible row is not listed, except the Sources hub.

Tests fail when a `Pref` has no category or section, appears twice, sits somewhere other than the structure page says, shares a label with another row, or when a category other than a hub falls below three rows on the full build.

## Rows, paths and search

Settings is drawn by `glass_bench_widgets::settings::SettingsScreen` over a `SettingsModel` that `view_settings/model.rs` builds from the registry each frame. Sections, segmented choices, sliders, toggles, pickers, chevrons with live hints and detail lines all come from the widget. Only Sources keeps its own card rows (five buttons per source), through the widget's custom row slot.

`settings_rows` builds a `glass_bench_core::settings::SettingsModel` from the registry. Every row has a path `category/row` in lower case with hyphens, for example `picture/quality` or `sound/audio-output`, and every category a path such as `subtitles`. A path written for the old categories (`picture/quality`, `system/logs`) still opens its row. `App::open_settings(path)` opens Settings on that row (or selects that category) from any screen; an unknown path changes nothing. Typing letters while Settings has focus searches labels, help and category names and moves focus to the first match; letters typed within 1.2 seconds add to the query. glass_bench's `ui::SettingsView` is not used because the rows carry live values, a summary per category, icons, the help strip and the Sources cards.

## Categories

The grouping, the sections and the reason for each row's home are in [settings-structure.md](settings-structure.md). The rows for Network, the OS updates, HDMI control (CEC), HDMI input and Display link exist only in a build with the `os` feature, see [os-feature.md](os-feature.md). Without it Remote and network holds only Phone remote and is listed while the phone remote runs.

| Category | Rows |
|---|---|
| Sources | each source with Edit, Test, Disable, Move up, Remove, and Add source; Channels, Tuner status, Scan for channels and the three guide rows with a tuner source; Metadata services |
| Picture | Quality, Render scale, Deinterlacing, Deinterlacing quality, HDR output, Display link, Safe area margin, Screensaver |
| Sound | Audio output, Speakers, Test sound, Volume, Mute, Audio delay, Receiver, Passthrough |
| Subtitles | size, plate, opacity, position, delay |
| Accessibility | Reduced motion, High contrast, Key hints |
| Remote and network | Phone remote, HDMI control, HDMI input, Wi-Fi and address |
| System and updates | App update and the OS update rows when available, About this box, Benchmark, Logs, Clear cache |

## Stored values

Every value a row changes is stored in `config.db` through `tv_store::settings` and read back at start by `App::load_saved_settings`.

| Key | Row | Default |
|---|---|---|
| `quality` | Quality (`auto`, `low`, `medium`, `high`) | `auto` |
| `render_scale` | Render scale | automatic |
| `reduced_motion` | Reduced motion | off |
| `high_contrast` | High contrast | off |
| `safe_area` | Safe area margin, percent | 0 |
| `screensaver` | Screensaver, an index into never, 1, 5, 15, 30 minutes | 5 minutes |
| `key_hints` | Key hints | on |
| `scroll_anchor` | scroll anchor | 0.38 |
| `audio`, `subtitles`, `deinterlace` | the Audio, Subtitles and Playback rows | |
| `live_list_view`, `guide_background`, `guide_quiet`, `guide_only_idle` | Live TV rows | |
| `metadata_*` | Metadata screen | |

A quality pinned for one run with `--bench-quality` is not stored. `crates/tv-app/tests/stored_settings.rs` changes each value, restarts and checks it, and checks that every older key is still read and written the same way. Only a key whose value changed is written, so a value that was never touched is never stored.

## Settings that must not silently disable a capability

A stored value is allowed only when it is a real preference the user can see and expect. HDR is not one: it is decided from the display and the content (`tv_core::hdr::decide_hdr_output`). The `hdr_output` key and its row are gone, `tv_store::settings::RETIRED` lists it and `App::load_saved_settings_from` deletes any stored copy at start. For support, `TVBENCH_HDR=off` forces SDR for one run, and the Output row of the playback info panel has a Show as SDR button (Show as HDR on the Why SDR row undoes it), neither is stored.

| Key | Can it turn a capability off | Decision |
|---|---|---|
| `hdr_output` | yes, all HDR video played as SDR | removed, retired key deleted at start |
| `refresh_match` | Off stops mode switching | kept: a visible Match refresh rate row, default Auto, some displays blank during a switch |
| `deinterlace` | Off shows interlaced video combed | kept: a visible row, default Auto, a person may prefer the raw picture |
| `audio` (`passthrough`) | false means PCM | kept: passthrough is read only today, shown on the Receiver row |
| `metadata_*` | a source set off hides its artwork | kept: set per source on the Metadata screen, shown there |
| `quality`, `render_scale` | a cap on picture quality | kept: Auto is the default, the row shows a lower choice |
| `guide_background` | no background guide refresh | kept: a visible Live TV row, default on |
| `log_level` | less log detail | kept: set with `tvbench log level`, default info |

## Keys

Up from the category column or from a row reaches the menu. Right or Select on a category moves into its rows, Escape from a row returns to the category column, Escape from the column goes back to the menu. Left and Right on the menu switch pages. Each category remembers its focused row. A long category scrolls with the shared anchor rule and glides on `ScrollState`, at the same speed at any frame rate.

## Audio output

On a desktop with a sound server the first choice is `System default`, shown with the name the server reports for the default sink. The next choices are each sink the server lists, read with `pw-dump`. Test sound plays a one second tone through the chosen output, says `You should hear a tone`, and shows the sink error text when the output does not open. Rules for what the player opens are in [player.md](player.md) and [audio.md](audio.md).
