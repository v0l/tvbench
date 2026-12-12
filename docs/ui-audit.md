# UI audit

Where each shared UI concern is implemented today, how the copies differ, which copy is the base, and where the shared owner lives. The `home` column says which crate owns the concern: `glass_bench` (the public UI crates, generic, no tvbench types) or `tvbench` (content, copy and layout specific to this app). A concern whose home is glass_bench and that glass_bench does not have yet is built there, never as a second private copy in tvbench. [ui-guide.md](ui-guide.md) is the rule book that follows from this table.

Counts are of `crates/tv-app/src` on the current main. A "copy" is a separate implementation of the same rule, not a call site.

## Summary

| Concern | Copies | Best base | Home | glass_bench has it |
|---|---|---|---|---|
| Vertical and horizontal scroll | 11 | `tv_core::scroll::scroll_target` plus `glass_bench_ui::list::ScrollState` | glass_bench | partly: `ScrollState` (wheel, fling, glide), `ListMetrics`, `scroll_thumb`; lacks the anchor rule and the hover rule |
| Focus and navigation | 2 models (FocusGrid, private `sel` index in 9 files) | `glass_bench_core::focus::FocusGrid` | glass_bench | yes: `FocusGrid`, `KeyState`, `Nav`, `Jump`; lacks a nav stack |
| Back handling | 15 handlers | `App::press(Key::Back)` with the shell's back pill | glass_bench (stack and rule), tvbench (screens) | no: no nav stack, no Back rule, no back pill |
| Key maps | 14 hand written `press` functions, 1 to 8 `match key` each | `FocusGrid::press` returning `Action` | glass_bench | no |
| Text input and on screen keyboard | 5 painted fields, 4 keyboards | `text_widget::paint` plus `tv_core::setup::Keyboard` | glass_bench (field, caret, IME), tvbench (key layout copy) | partly: `TextField`, `ui::input::text_input`, `winit_ime`; lacks the on screen keyboard |
| Pointer and touch | 1 classifier, 6 routing ladders | `glass_bench_core::input::Input` (tap, drag, wheel, fling, long press) | glass_bench | partly: classifier yes; hit registry and edge swipe Back no |
| Lists, rows, cards | 7 row painters, 1 card | `glass_bench_ui::card`, `panel::paint_list` | glass_bench (components), tvbench (media card art) | partly: `card`, `list_view`, `ListMetrics`, `segmented`, `slider` |
| Panels and dialogs | 3 kinds (`Panel` trait, network view, setup and sources flows) | `panel::Panel` | glass_bench (frame), tvbench (content) | partly: `glass`, no dialog or panel frame |
| Toasts | 1 (`ToastStack` in `App`, tvbench wrapping painter) | `glass_bench_ui::toast::ToastStack` | glass_bench | adopted; waiting on glass_bench gap for multi line wrap |
| Empty and loading states | 8 call sites, 3 wordings | `ui::message`, `ui::skeleton_row` | glass_bench (painters), tvbench (copy) | yes: `message`, `message_fit`, `skeleton_row` |
| Settings rows | 4 row sets | `settings_registry` with `settings_rows::paint_row`, paths and search on `glass_bench_core::settings::SettingsModel` | glass_bench (row kinds and model), tvbench (row painter, keys, categories) | partly: `SettingsModel` adopted; `ui::SettingsView` does not fit the live values and Sources cards |

## Scroll

| File and function | State | Focus follow | Wheel and drag | Differs |
|---|---|---|---|---|
| `view_home/` `y_target`, `retarget`, `Pointable::scroll` | `Tween` y plus one `Tween` per shelf x | `scroll_target` | own clamp, 0.12 s tween | horizontal per row, row chosen by `hits.row_at` |
| `view_library.rs` `poster_scroll`, `retarget`, `scroll` | `Tween` | `scroll_target` with `end_room` and `clearance` | own clamp | indicator track at fixed 260 |
| `view_search.rs` `retarget`, `scroll` | `Tween` | `poster_scroll` from Library | own clamp | no indicator |
| `view_details/` `y_target`, `scroll` | `Tween` x and y | `scroll_target` for the season rail only | horizontal only, vertical ignored | no indicator |
| `view_live/` `scroll`, step at line 970 | `Tween` | `scroll_target` | own clamp, remembers `last_focus_row` | uses `glass_bench_ui::ListMetrics` |
| `view_settings/` `scroll`, `glide_to` | `glass_bench_ui::ScrollState` | `scroll_target` passed to `ScrollState::scroll_to` | `ScrollState` wheel and clamp | glide speed is the same at any frame rate |
| `view_setup/`, `view_sources/` `step` | `Spring` in rows | `scroll_target` in row units, rounded | through `App::scroll_flow_list` | integer rows, copied code |
| `view_network/` `paint` | `first: usize` window | own rule: keep inside a window | through `scroll_flow_list` | no anchor rule |
| `view_scan/` `keep_in_view` | `top: usize` per column | own rule, has tests | none | no anchor rule |
| `panel.rs` `paint_list` | none, recomputed per frame | `scroll_target` in row units | through `scroll_flow_list` | stateless |
| `info_panel.rs` `focus_scroll`, `paint_column` | `offset` argument | `scroll_target` | none | stateless |
| `app/pointer_input.rs` `scroll_flow_list` | `list_drag` accumulator | turns drag into Up and Down keys | | a second wheel path for flows |

Duplicates: 11 scroll owners, 9 private wheel clamps, 4 different indicator tracks. The hover rule (`Env::pointer_focus`) is honoured by setting a flag around `focus_at` in `pointer_input.rs` and reading it in 3 views; the others rely on `focus_at` never calling `retarget`. Best base: `scroll_target` (table and property tests in `tv-core/src/scroll.rs`) for the anchor, `glass_bench_ui::list::ScrollState` for wheel, fling and glide. Tests: `scroll_anchor.rs`, `hover_scroll.rs`, `panel_touch.rs`.

## Focus and navigation

| Model | Files | Differs |
|---|---|---|
| `FocusGrid` with `FocusAnim` | home, library, search, details, settings, live | the shared model |
| private `sel: usize` with hand rolled Up and Down | channels, fixmatch, metadata, network, scan, setup, sources, tuner, `panel.rs` | no column memory, no `Align`, each clamps differently |
| `tv_core::setup::Keyboard` (a `FocusGrid` inside) | setup, sources, network, metadata, fixmatch | the keyboard's own grid |

Region focus (Menu, Content, Overlay) is owned once by `app/shell.rs`. Pointer focus enters through `Pointable::focus_at` on top level screens, `Panel::focus_cell` on panels and `focus_at` methods with other signatures on network, sources and setup.

## Back handling

| Where | How Back is handled |
|---|---|
| home, library, search, settings | `FocusGrid::press` returns `Action::Back`, view returns `Outcome::Back` |
| settings rows | `Action::Back` leaves the rows for the category column |
| details | `Action::Back` starts the close animation |
| live | 6 `Key::Back` arms over grid, list, chips and the programme panel |
| channels, tuner | `Key::Back` returns `PanelOutcome::Close` |
| metadata, fixmatch | keyboard first (`KeyOutcome::Back` closes it), then `PanelOutcome::Close` |
| network | `back()` steps pages, keyboard first |
| scan | Back stops a running scan, a second Back closes |
| setup, sources | the `tv_core` state machines step back |
| player | `overlay.rs`: menus, then the bar, then stop |
| shell | Back in the Menu goes Home |

Routes into Back: Escape and Backspace (outside a field) in `glass_bench_core::input`, the mouse Back and right buttons, the remote Back key (`app/remote.rs`), the edge swipe (`touch_back.rs`, desktop window only), the back pill (`pointer_input.rs` `paint_back_control`, pointer mode only). The back pill is drawn by the shell for every pushed view; that part is already one owner. The order "close the keyboard first" is written 4 times.

## Text input and the on screen keyboard

| Field | Painter | Keyboard |
|---|---|---|
| Search | `text_widget::paint` | own 4 row letter grid `KEYS` in `view_search.rs` |
| Setup | `text_widget::paint` | `Keyboard` painted with `osk::paint_key` in `view_setup/` |
| Sources editor | `text_widget::paint` | the same keyboard painter copied in `view_sources/` `paint_keyboard` |
| Network, metadata, fixmatch | `osk::paint_entry` | `osk::paint_entry` |
| Live channel number | `view_live/` `paint_entry`, own text box | digits only |

Text reaches the field through 5 ladders in `app.rs` (`type_text`, `backspace`) and `pointer_input.rs` (`apply_edit`, `submit`, `text_entry_active`), each an `if let` chain over setup, sources, network, panel, search. Keyboard ownership (window or device) has one owner, `device_input.rs` `keyboard_owner`. Caret placement by pointer has one owner, `pointer_input.rs` `pointer_press` with `FieldGeom`. `osk::system_keyboard` decides whether the on screen letters show, read in 3 views. glass_bench has `TextField`, `ui::input::text_input` (layout, caret, index at x) and `winit_ime`; tvbench uses only `TextField`.

## Pointer and touch

| Part | Owner | Copies |
|---|---|---|
| Tap, drag, wheel, fling, long press classification | `glass_bench_core::input::Input` | 1 |
| Touch slop before a drag | `touch_slop.rs` on top of `Input`'s own `TOUCH_SLOP` | 2 radii (12 in `Input`, 10 times scale in `window.rs`) |
| Edge swipe Back | `touch_back.rs` | 1, desktop window only |
| Hit registry | `pointer::Hits` | 1, filled by each painter |
| Routing a command to the view | `pointer_input.rs` `hover`, `click`, `scroll`, `navigate`, `apply_edit`, `submit` | 6 ladders over setup, sources, network, panel, page |

## Lists, rows and cards

| Painter | Row height | Used by |
|---|---|---|
| `panel::paint_list` | `ROW_H` 92 | channels, tuner, metadata, fixmatch |
| `view_settings/paint.rs` `paint_rows` | `settings_rows::paint_row` | settings rows |
| `view_settings/sources.rs` `paint_sources` | own | settings Sources |
| `view_network/` `paint_list` | `ROW_PITCH`, glass per row | network |
| `view_setup/` `paint_menu` | own | setup |
| `view_sources/` `paint_list`, `paint_card` | own | sources editor |
| `view_live/` `paint_list`, `paint_grid` | `ListMetrics` | live |
| `view_scan/` `paint_transponders`, `paint_services` | own | scan |
| `ui::card` and `card_captioned` (glass_bench card) | theme | home, library, search, details |

Literal sizes (a number of two or more digits with `.0`) per view file: sources 109, scan 90, setup 85, settings 78, home 67, details 60, info panel 46, library 40, network 38, live 37, panel 36, search 33.

## Panels, dialogs, toasts, empty and loading states

| Concern | Copies | Note |
|---|---|---|
| Panel frame | `panel::paint_backdrop` (5 users), network and setup paint their own | |
| Confirm dialog | settings (OS install), network (keep or revert) | two wordings, two layouts |
| Toast | `ToastStack` in `App`, painted by `glass_bench_ui::layout_toasts_broken` and `toast_stack` in `App::paint_toasts` | |
| Empty state | `ui::message` at 8 sites; "Nothing here yet." twice, other copy elsewhere | |
| Loading | `ui::skeleton_row` in home, library, search; "Loading channels" text in live and channels | |

## Settings rows

| Row set | File | Storage |
|---|---|---|
| Registry rows | `settings_registry.rs`, painted by `settings_rows::paint_row` from `view_settings/paint.rs`; paths and search in `settings_rows.rs` on `glass_bench_core::settings::SettingsModel` | `tv_store::settings` keys in `config.db` |
| Metadata | `view_metadata/` own rows on `panel::paint_list` | `tv_store::settings::METADATA_*` |
| Network | `view_network/` own rows | the network helper, not config.db |
| Sources | `view_settings/sources.rs` and `view_sources/` | the sources store |

Stored keys (`tv_store::settings::DEFAULTS`): `audio`, `subtitles`, `deinterlace`, `render_scale`, `scroll_anchor`, `reduced_motion`, `high_contrast`, `key_hints`, `metadata_sources`, `metadata_threshold`, `metadata_paused`, `metadata_while_playing`, `metadata_budget`, `live_list_view`, `guide_background`, `guide_quiet`, `guide_only_idle`, `quality`, `safe_area`, `screensaver`, `hdr_output`, `log_level`. The phone remote keeps its pairing in `remote.json` beside config.db. Every row that changes a value stores it; `stored_settings.rs` restarts the app and checks.

The Metadata and Network panels keep their own row painters on `panel::paint_list`: their rows are actions with live status lines, not `Pref` values, so they stay off `settings_rows::paint_row` until the glass_bench row kinds cover status rows.

## Gaps found while adopting

What tvbench now takes from the pinned glass_bench, and where the shared part could not replace the tvbench code yet. Each gap is an API change for glass_bench; tvbench adopts it once the pin moves.

| Part | Adopted in | Gap | Where it shows |
|---|---|---|---|
| `CardLook` | `ui.rs` `card_look`, the tvbench copy deleted | none | |
| `ToastStack` | `app.rs` keeps toast state, timing and painting on the stack, long text wraps to three lines with `layout_toasts_broken` | none | `toast_layout.rs` |
| `ToastStack` | `app.rs` | `ToastView` gives no way to read the text of the toast on screen by id without cloning every view, so `App` keeps the shown text beside the stack | `App::toast_text` |
| `text_input_layout`, `TextInputState`, `text_input_geometry` | `text_widget.rs` (caret, scroll, selection and preedit geometry) | the theme tokens are per theme, not per field: tvbench sets `text_size` and `pad` on a copy of the theme for each field | `text_widget::paint` |
| `text_input` painter | not adopted | it draws the whole string shifted left under a clip, so the layout check reads text starting outside the window; it also paints the `pill_focus` fill where tvbench fields sit on glass | `scenes.rs` `search_long_query`, `hints_search_cjk` |
| `ScrollState` | `view_settings/` (offset, wheel, glide) | none for Settings | `settings_categories.rs` `settings_scroll_moves_at_the_same_speed_at_any_frame_rate` |
| `core::scroll::Scroller` | `view_live/`, `view_home/`, `view_library.rs`, `view_search.rs`, `view_details/`, `view_setup/`, `view_sources/` (offset, wheel, drag, timed glide, reduced motion, extent clamp) through `ui::scroller()` and `ui::wheel_glide()` | `Scroller` has no end room or top clearance: `max()` is `content - viewport`, so the last row cannot reach the anchor line. tvbench wraps it with `tv_core::scroll::ScrollSpec::screen(content, view, anchor)`, which adds `view * (1 - anchor)` of end room; each full screen list (home, library, search, details, live, settings) passes `spec.extent()` to `set_extent` and `scroll_target(&spec, ..)` to `scroll_to`. Gap for glass_bench: `ScrollConfig::trailing_inset: f32` or `Scroller::set_insets(&mut self, leading: f32, trailing: f32)`, where `max()` becomes `content - viewport + trailing` when content is longer than the viewport, plus `ScrollTarget::offset_for` honouring the same inset and a top clearance | `Pointable::scroll` in each view; `scroll_walk.rs` walks every row |
| `ScrollState` | `view_settings/` with `with_timed_glide(ui::wheel_glide())` | `ScrollState::follow_focus` keeps a margin, not the anchor, so `view_settings/paint.rs` still passes `scroll_target` to `scroll_to` | `view_settings/paint.rs` |
| scroll indicator | `Indicator::of` in `pointer.rs` builds the thumb for home, library, live and settings | glass_bench has `scroll_thumb` and `scroll_view` but no painter for an indicator outside the content, drawn beside the window edge in pointer mode | `pointer.rs` |
| `Scroller` | not adopted in `view_network/` (`first`), `view_scan/` (`top`), `panel.rs` `paint_list`, `info_panel.rs` | row index windows that are recomputed every frame with no state; a `Scroller` over row units needs a stateless `offset_for(selected)` helper | `view_scan/mod.rs` `keep_in_view` |
| `Gesture::Drag` | flow lists (`scroll_flow_list` in `app/pointer_input.rs`) still turn a finger drag into Up and Down presses | needs the router and a `Scroller` per flow list, part of the router slice | `app/pointer_input.rs` |
| `ScrollState::follow_focus` | not used | it keeps the row inside a margin; tvbench uses the anchor rule `scroll_target`, so the anchor has to be computed outside and passed to `scroll_to` | `view_settings/` `paint` |
| `segmented_control` | `view_live/` `paint_chips` with `Overflow::Scroll` and no track | none | `live_chips_layout.rs` |
| `scroll_thumb` | `ui::row_scroll_thumb` for the Sources editor and Setup lists, the private track and knob deleted | none | `view_sources/paint.rs`, `view_setup/paint.rs` |
| `panel_frame`, `dialog` | not adopted | `panel_frame` centres a fixed size box; the Metadata, Network, Channels, Logs and Tuner panels are a left column list under a heading that fills the screen height, so a column frame with a title row, a sub line and a header meter is missing. The keep or revert page in Network and the install confirm in Settings are a page and a row state, not modal dialogs, so `Dialog` has nothing to replace until they become modal | `panel.rs` `paint_list`, `view_network/` `paint_list` |
| `slider`, `stepper` | nothing to replace | tvbench has no slider; volume, delay and sizes are choice rows | |
| `message`, `message_fit`, `skeleton_row`, `card` | already used through `ui.rs` | none | |

## Screens that break the written rules

| Screen | Rule | What happens |
|---|---|---|
| Network, scan, setup, sources, panels | the shared anchor rule for long lists | network and scan keep their own window rules |
| Search, details | every scrolled screen shows a scroll indicator to the pointer | no indicator |
| Panels, network, setup, sources | a finger drag scrolls the list | a drag is turned into Up and Down presses, one per row pitch |
| Edge swipe Back | the same on every platform | only the desktop window path reads it; the direct display and webOS do not |
| Text entry | Back from a text field first closes the keyboard | true for network, metadata, fixmatch; search leaves for the Menu with the query kept |
