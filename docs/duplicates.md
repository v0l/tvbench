# One definition only

Every component, helper, row painter, scroller, key map, dialog, keyboard, parser and constant exists once. [ui-audit.md](ui-audit.md) lists where each shared concern lives.

## The check

`scripts/check-duplicates.sh` builds `tools/dupcheck` and runs in a few seconds. It fails on:

- a new clone: 12 or more similar lines (names, numbers and strings ignored) shared by two different `.rs` files under `crates/*/src`, or a known clone that grew
- a new function whose name starts with a role prefix listed in `scripts/duplicates/roles.txt` (`paint_row`, `paint_card`, `paint_chip`, `paint_pill`, `paint_list`, `paint_keyboard`, `draw_keyboard`, `paint_entry`, `scroll_to`, `ensure_visible`, `hover`, `handle_key`) outside the one file that owns the role
- a new top level function in tvbench with the same name as a `pub fn` exported by the pinned glass_bench

Test code after `#[cfg(test)]` is not scanned.

## Modes

| Command | Use |
|---|---|
| `scripts/check-duplicates.sh` | everything, in CI and `scripts/ci-local` |
| `scripts/check-duplicates.sh --changed` | only the changed files, before every commit, part of `scripts/ci-local --fast` |
| `scripts/check-duplicates.sh --report 20` | the biggest clones, largest first |
| `scripts/check-duplicates.sh --shrink` | rewrite the baseline after deleting copies |

## The baseline

`scripts/duplicates/baseline.txt` lists the clones and role members that exist today. It may only shrink: when you delete a copy, run `--shrink` and commit the smaller file. Never add a line by hand and never raise a number. Each entry carries the tracker issue that will delete it.

## Role members left in the baseline

Each row names the glass_bench function with the nearest job and the one difference that keeps the tvbench function.

| tvbench function | glass_bench function | Difference |
|---|---|---|
| `app/pointer_input.rs` `hover` | `router::hover` | the caller: sends player hover to the overlay and the menu hit to the shell, then calls `router::hover` |
| `programme_card.rs` `paint_card` | `glass_bench_ui::card` | `card` is a poster tile with art and corner pills; this is a text card of channel logo, programme title and times |
| `view_settings/frame.rs` `paint_card` | `Tree::button`, `Tree::row` | builds the five button row of a source card inside the glass_bench tree; no glass_bench source card exists |
| `view_sources/paint.rs` `paint_card` | `glass_bench_ui::card` | a pick card with a device icon fetched by URL and three text lines, no poster art |
| `view_live/paint.rs` `paint_chips` | `segmented_control` | the caller: builds the segments and state for the group chips, then calls `segmented_control` |
| `view_live/paint.rs` `paint_chip` | `glass_bench_ui::pill` | draws the focused chip as a lit pill inside the segmented row; `pill` has no focus state |
| `view_live/paint.rs` `paint_entry` | none | the channel number typed on the remote; glass_bench has no numeric entry overlay |
| `view_setup/paint.rs` `paint_entry` | `osk::paint_keys` | uses `osk::paint_keys` for the keys; the side panel with the sub text is the only own part |
| `view_live/paint.rs` `paint_list`, `live_paint.rs` `paint_list_row` | `list_view`, `ListMetrics` | a channel row with logo, number, programme and progress; `list_view` draws columns of text cells |
| `view_network/paint.rs` `paint_list`, `view_sources/paint.rs` `paint_list` | `list_view` | heading and status panel, then the shared `flow_list::paint_flow_rows`; only heading and status differ per flow |
| `tv-core/src/epg.rs` `scroll_to_now` | none | a method of the programme guide model, no glass_bench guide model exists |

## Fixing a failure

Delete the copy and call the existing one. If the existing one does not do enough, change it where it lives, additively, with tests. If it lives in glass_bench, change glass_bench.
