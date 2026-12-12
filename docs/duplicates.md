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

## Fixing a failure

Delete the copy and call the existing one. If the existing one does not do enough, change it where it lives, additively, with tests. If it lives in glass_bench, change glass_bench.
