# UI guide

The rules for any change to a tvbench screen. [ui-audit.md](ui-audit.md) lists where each concern lives and the glass_bench gaps still open; this file says what a change must do.

## Before you start

1. Search for it first: every component, helper, row painter, scroller, key map, dialog, keyboard, parser and constant exists once. Search this repo, glass_bench, lumina-video, hwmedia and [ui-audit.md](ui-audit.md). If it exists, use it and change it if it is not enough. A second copy is a defect. Run `scripts/check-duplicates.sh --changed` before every commit ([duplicates.md](duplicates.md)).
2. Load the frontend design skill (`load_skill frontend-design`) and follow its plan, build and critique passes.
3. Read glass_bench `docs/parts.md` and `docs/app-guide.md` in the pinned rev. If a part covers the concern (scroll, Back, key maps, gestures, text focus, keyboard, settings rows, dialogs, toasts, empty states, lists), use it.
4. Find the tvbench component you will reuse in the module map below. A new screen composes existing parts; it does not write its own scroll, key handling, text input or hit testing.
5. If the part you need is generic and glass_bench lacks it, ask for it there and add a row to the gap table in [ui-audit.md](ui-audit.md). Do not write a private copy in tvbench.

## Module map

| Concern | Owner |
|---|---|
| Focus grid, key repeat | `glass_bench_core::focus` (`FocusGrid`, `KeyState`) |
| Input classification: tap, drag, wheel, fling, long press, text edits | `glass_bench_core::input::Input` |
| Text field model | `glass_bench_core::text_field::TextField` |
| Text field painting, caret, scroll inside the field | `crates/tv-app/src/text_widget.rs` over `glass_bench_ui` `text_input_layout`, `TextInputState`, `text_input_geometry` |
| List geometry | `glass_bench_ui::ListMetrics` (`row_top`, `visible`, `row_rect`) |
| Scroll offset, wheel, glide | `glass_bench_ui::ScrollState` (Settings); the timed `Tween` screens move when glass_bench has a timed glide |
| Anchor scroll rule | `tv_core::scroll::scroll_target` with `ScrollSpec::new(content, view, anchor).end_at_anchor()` (end room so the last row reaches the line; `extent()` goes to the `Scroller`) |
| Toasts | `glass_bench_ui::ToastStack` in `App` (`App::show_toast`), painted by `App::paint` |
| Cards | `glass_bench_ui::card` with `ui::card_look` |
| Buttons, pills, messages, skeletons | `crates/tv-app/src/ui.rs` over `glass_bench_ui` (`message`, `skeleton_row`, `skeleton_column`) |
| Region focus, the menu, the back pill | `crates/tv-app/src/app/shell.rs`, `app/pointer_input.rs` |
| Hit registry | glass_bench `router::Hits` |
| Settings categories and rows | `crates/tv-app/src/settings_registry.rs` (data), `settings_rows.rs` (row painter, paths, search) |
| Settings storage | `tv_store::settings` keys in `config.db`, loaded by `App::load_saved_settings` |
| Panels | `crates/tv-app/src/panel.rs` (`Panel`, `paint_list`, `paint_plain_list`, `paint_backdrop`) |
| Row lists of the setup and source flows | `crates/tv-app/src/flow_list.rs` (`paint_flow_rows`) |

Each screen is a module directory under `crates/tv-app/src/view_*/`: `mod.rs` holds the state and the small methods, and child files hold painting (`paint.rs`), key handling (`keys.rs` or `actions.rs`), pointer handling (`input.rs`) and data (`rows.rs`, `values.rs`, `jobs.rs`). No view file passes 600 lines.

## Checklist for every UI change

- Reuse the shared scroll, focus, text field and components. No new scroll offset, key handler, text input or hit test in a view.
- No colours, sizes or spacing invented in the screen: take them from the theme, the layout and the shared row painters.
- Back works by key, remote, pointer (the back pill) and touch on every pushed screen.
- The screen has an empty, a loading and an error state.
- The state layout check (`crates/tv-app/tests/state_layout.rs`) and the Back check (`crates/tv-app/tests/back_navigation.rs`) cover the new screen.
- Stills read at 1280x720, 1920x1080, 3840x2160, 390x844 and 412x900, rendered with both `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json` and `__EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent` so the software renderer is used.
- `scripts/ci-local` passes: it runs the docs check and `scripts/check-ui-rules.sh`.
- A test for every rule the change relies on.

## The UI rules lint

`scripts/check-ui-rules.sh` runs in CI and in `scripts/ci-local`. `scripts/test-ui-rules.sh` plants each violation in a scratch tree and checks the rule fires.

| Rule | Fails when | Allowed in |
|---|---|---|
| `no-egui` | any file uses egui | nowhere |
| `no-winit-in-views` | a view reads raw window or input events | the shell and `app/` |
| `no-private-toast` | a file defines its own `Toast` type | nowhere, use `ToastStack` |
| `no-private-cardlook` | a file defines its own `CardLook` | nowhere, use `ui::card_look` |
| `no-hit-test-in-views` | a view tests a pointer point against a rect | `app/pointer_input.rs` |
| `settings-storage` | a view or the settings modules write a JSON file | nowhere, store through `tv_store::settings` |
| `no-frame-lerp-scroll` | a scroll offset eases by a fraction per frame | nowhere, use `ScrollState` or a timed `Tween` |
| `text-field-owner` | a file measures or paints a text caret | `text_widget.rs`, `osk.rs` and the views that call `text_widget::paint` |
| `max-view-lines` | a view file passes 600 lines | nowhere, split it into a module |
| `shared-look` | a Settings file builds a surface style, effect stack or theme of its own | nowhere, the look comes from `ui::cinema_theme` through `view_settings::look` |
| `shared-row-surface` | `live_paint.rs` or `panel.rs` fills a row rect with a private radius and alpha | nowhere, use `ui::paint_row` |

Scroll owner, Back and key map rules join this table when the glass_bench scroller, nav stack and key maps are adopted.

## Add a screen in 10 steps

Worked example: a Recordings screen listing recorded programmes.

1. Load the frontend design skill and sketch the screen in words: a heading, a list, an empty state ("No recordings yet", "Record from the guide with Select").
2. Add `Destination::Recordings` to `nav.rs` (or push it from a row as an Overlay) and a `Page::Recordings` arm in `app.rs`.
3. Create `crates/tv-app/src/view_recordings/mod.rs` with `RecordingsView { grid: FocusGrid, hits: Hits, scroll: ScrollState, rows: Vec<..> }`.
4. Load data in a `crate::jobs::Job` started in `new` and polled in `step`; set `loading` until it lands.
5. Lay rows out with `ListMetrics::new(n, row_h, gap, 1)` and follow focus with `scroll_target` passed to `ScrollState::scroll_to`.
6. Paint in `view_recordings/paint.rs` with the shared row painter (`panel::paint_list`), `ui::message` for empty and error, `ui::skeleton_column` for loading.
7. Register every row with `self.hits.item(rect, Some(clip), row, col)` while painting; never test points yourself.
8. Implement `nav::Screen` (grid, press, show_focus) and the glass_bench `router::Surface` plus `page::PageSurface` (hits, focus_at, navigate, press, scroll, scroll_bar) in `view_recordings/input.rs`. Return `Outcome::Back` from `press` for Back.
9. Add the screen to `scenes.rs` and to the state layout and Back checks; add a test for its key path, pointer path and empty state.
10. Render stills at the five sizes with the software renderer, read them, and run `scripts/ci-local`.

## Add a Settings row in 3 steps

1. Add a `Pref` variant in `view_settings/prefs.rs` and a `row(Pref::X, Kind::Toggle)` (or `row_if` with a `Context` condition) to its category in `settings_registry.rs`. The registry tests fail until it sits in exactly one category; `settings_rows` gives it the path `category/row` for deep links and search.
2. Give it a label, value and help in `view_settings/values.rs` `data`, and its action in `view_settings/actions.rs` `select` (and `nudge` for Left and Right).
3. If it is stored, add a `Key` and a default to `tv_store::settings`, read it in `App::load_saved_settings_from` and write it in `persist_simple_settings`; extend `crates/tv-app/tests/stored_settings.rs` with a restart test.

## Mistakes made and what prevents them

| Mistake | What prevents it now |
|---|---|
| Hovering the pointer over a list scrolled it | `Env::pointer_focus` skips the scroll to focus step; `hover_scroll.rs` |
| Search text ran past its field | `text_widget::paint` clips and scrolls through `TextInputState::fit`; `search_long_query` scene |
| A caption printed over the next card | `ui::caption_sub_y` and the card text box checks in `state_layout.rs` |
| The first frame showed no text | `scenes.rs` violations check the first painted frame |
| Back did nothing on a screen | `back_navigation.rs` walks every pushed view and panel by key, remote Back and the pointer back pill; edge swipe Back is desktop only and moves to the glass_bench nav stack |
| A click landed on a different cell than the one drawn | one `Hits` registry filled by the painter; `no-hit-test-in-views` |
| Each screen kept its own scroll anchor | `scroll_target` and `scroll_anchor.rs`; `no-frame-lerp-scroll` |
| Text drawn outside the window | `violations` in `scenes.rs`, run at five sizes |
| Settings that reset on restart | stored keys in `tv_store::settings`; `stored_settings.rs` |
| Settings scroll speed followed the frame rate | `ScrollState` in Settings; `settings_scroll_moves_at_the_same_speed_at_any_frame_rate` |
