# One definition only

Every component, helper, row painter, scroller, key map, dialog, keyboard, parser and constant exists once. Search for the concern before writing a new one: it lives in glass_bench, lumina-video, hwmedia or this repo.

## The check

`scripts/check-duplicates.sh` installs the shared `dupcheck` tool from glass_bench (its rev is `[workspace.metadata.dupcheck]` in `Cargo.toml`, next to the glass_bench pins) and runs it in a few seconds. The tool, its tests and its rules live in glass_bench `docs/dupcheck.md`; this repo keeps only its configuration in `scripts/duplicates/`: `sources.txt`, `roles.txt` and `baseline.txt`. The script points `DUPCHECK_DEPS` at the pinned glass_bench, lumina-video and hwmedia sources. It fails on:

- a new clone: 12 or more similar lines (names, numbers and strings ignored) shared by two different `.rs` files under the folders in `sources.txt`, or a known clone that grew
- a new function whose name starts with a role prefix listed in `scripts/duplicates/roles.txt` (`paint_row`, `paint_card`, `paint_chip`, `paint_pill`, `paint_list`, `paint_keyboard`, `draw_keyboard`, `paint_entry`, `scroll_to`, `ensure_visible`, `hover`, `handle_key`) outside the one file that owns the role
- a new top level function in tvbench with the same name as a `pub fn` exported by the pinned glass_bench, lumina-video-core or hwmedia

Test code after `#[cfg(test)]` is not scanned.

## Modes

| Command | Use |
|---|---|
| `scripts/check-duplicates.sh` | everything, in CI and `scripts/ci-local` |
| `scripts/check-duplicates.sh --changed` | only the changed files, before every commit, part of `scripts/ci-local --fast` |
| `scripts/check-duplicates.sh --report 20` | the biggest clones, largest first |
| `scripts/check-duplicates.sh --shrink` | rewrite the baseline after deleting copies |

## The baseline

`scripts/duplicates/baseline.txt` lists the clones and role members that exist today. It may only shrink: when you delete a copy, run `--shrink` and commit the smaller file. Never add a line by hand and never raise a number. The baseline holds the 17 clone pairs and the 8 functions that share a name with a dependency export (`name	dependency	file	function`); each is to be deleted or renamed, never added to.

## Renamed role members

The 13 role-named functions were renamed to what they draw, so the baseline has no role member left. For each: the glass_bench function with the nearest job, whether it is the same job, and the difference. None of the 17 clone pairs in the baseline involves any of them (the clone detector reports frame.rs 396, setup paint.rs 8 and sources rows.rs 191, which are other functions).

| tvbench function | glass_bench function | Same job | Difference |
|---|---|---|---|
| `app/pointer_pick.rs` `pointer_over` (was `hover`) | `router::hover` | no | the caller: sends player hover to the overlay and the menu hit to the shell, then calls `router::hover` |
| `programme_card.rs` `draw_programme_summary` (was `paint_card`) | `glass_bench_ui::card` | no | `card` is a poster tile with art and corner pills; this is a text card of channel logo, programme title and times |
| `view_settings/frame.rs` `source_button_row` (was `paint_card`) | `Tree::button`, `Tree::row` | no | it calls them: the five buttons of a source card in the glass_bench tree; no source card part exists |
| `view_live/paint.rs` `draw_group_chips` (was `paint_chips`) | `segmented_control` | no | the caller: builds segments and state, then calls `segmented_control` |
| `view_live/paint.rs` `draw_typed_number` (was `paint_entry`) | none | no | the channel number typed on the remote; glass_bench has no numeric entry overlay |
| `view_live/paint.rs` `draw_channel_list` (was `paint_list`) | `list_view_with`, `ListMetrics` | no | the caller: builds the metrics and row painter, then calls `live_paint::channel_list`, which calls `list_view_with` |
| `live_paint.rs` `paint_channel_row` (was `paint_list_row`) | `list_view_with` row hook, `tile_cell` | no | the row painter handed to `list_view_with`: number, title, programme and progress in the cells it gives; the logo tile is `tile_cell` |
| `view_network/paint.rs` `draw_network_page` (was `paint_list`) | `list_view` | no | heading and status panel, then the shared `flow_list::paint_flow_rows` |
| `view_sources/paint.rs` `draw_source_page` (was `paint_list`) | `list_view` | no | the same: heading and status panel, then `flow_list::paint_flow_rows` |
| `tv-core/src/epg.rs` `window_to_now` (was `scroll_to_now`) | none | no | a method of the programme guide model; glass_bench has no guide model |

No row is left that draws what a glass_bench function already draws. The pick entry still draws its own device icon and three text lines, which `card` does not cover.

## Fixing a failure

Delete the copy and call the existing one. If the existing one does not do enough, change it where it lives, additively, with tests. If it lives in glass_bench, change glass_bench.
