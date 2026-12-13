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

## Renamed role members

The 13 role-named functions were renamed to what they draw, so the baseline has no role member left. For each: the glass_bench function with the nearest job, whether it is the same job, and the difference. None of the 17 clone pairs in the baseline involves any of them (the clone detector reports frame.rs 396, setup paint.rs 8 and sources rows.rs 191, which are other functions).

| tvbench function | glass_bench function | Same job | Difference |
|---|---|---|---|
| `app/pointer_pick.rs` `pointer_over` (was `hover`) | `router::hover` | no | the caller: sends player hover to the overlay and the menu hit to the shell, then calls `router::hover` |
| `programme_card.rs` `draw_programme_summary` (was `paint_card`) | `glass_bench_ui::card` | no | `card` is a poster tile with art and corner pills; this is a text card of channel logo, programme title and times |
| `view_settings/frame.rs` `source_button_row` (was `paint_card`) | `Tree::button`, `Tree::row` | no | it calls them: the five buttons of a source card in the glass_bench tree; no source card part exists |
| `view_sources/paint.rs` `draw_pick_entry` (was `paint_card`) | `glass_bench_ui::card`, `pill_focus` | partly | the focus fill and glow are `pill_focus`'s job and are drawn by hand here; the device icon from a URL and three text lines are not in `card` |
| `view_live/paint.rs` `draw_group_chips` (was `paint_chips`) | `segmented_control` | no | the caller: builds segments and state, then calls `segmented_control` |
| `view_live/paint.rs` `draw_play_button` (was `paint_chip`) | `glass_bench_ui::pill`, `pill_focus` | yes | a pill with a label and a focus state; `pill` plus `pill_focus` cover it, the own code only picks the lit colours |
| `view_live/paint.rs` `draw_typed_number` (was `paint_entry`) | none | no | the channel number typed on the remote; glass_bench has no numeric entry overlay |
| `view_setup/paint.rs` `draw_text_step` (was `paint_entry`) | `osk::paint_keys`, `glass_bench_ui::keyboard`, `TextInputLayout` | yes | the keys already go through `osk::paint_keys`; the field is drawn with the tvbench `text_widget`, glass_bench has `TextInputLayout` for it; only the side text is own |
| `view_live/paint.rs` `draw_channel_list` (was `paint_list`) | `list_view`, `ListMetrics` | partly | the loop over `ListMetrics::visible` is the glass_bench one; the rows are `draw_channel_row` |
| `live_paint.rs` `draw_channel_row` (was `paint_list_row`) | `list_view` rows, `ColumnWidth` | partly | a row with logo tile, number, title, programme and progress; `list_view` draws plain text cells and has no logo tile cell |
| `view_network/paint.rs` `draw_network_page` (was `paint_list`) | `list_view` | no | heading and status panel, then the shared `flow_list::paint_flow_rows` |
| `view_sources/paint.rs` `draw_source_page` (was `paint_list`) | `list_view` | no | the same: heading and status panel, then `flow_list::paint_flow_rows` |
| `tv-core/src/epg.rs` `window_to_now` (was `scroll_to_now`) | none | no | a method of the programme guide model; glass_bench has no guide model |

The two rows marked yes (play button, setup text step) and the three marked partly (pick entry, channel list, channel row) are the follow ups: the play button onto `pill_focus`, the setup text step onto `TextInputLayout`, the pick entry focus fill onto `pill_focus`, and the channel row onto a `list_view` logo cell. This is my reading of the glass_bench sources, not a pixel comparison.

## Fixing a failure

Delete the copy and call the existing one. If the existing one does not do enough, change it where it lives, additively, with tests. If it lives in glass_bench, change glass_bench.
