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
| Pointer and touch | 1 classifier, 1 router | `glass_bench_core::input::Input` (tap, drag, wheel, fling, long press) | glass_bench | partly: classifier yes; hit registry and edge swipe Back no |
| Lists, rows, cards | 7 row painters, 1 card | `glass_bench_ui::card`, `panel::paint_list` | glass_bench (components), tvbench (media card art) | partly: `card`, `list_view`, `ListMetrics`, `segmented`, `slider` |
| Panels and dialogs | 3 kinds (`Panel` trait, network view, setup and sources flows) | `panel::Panel` | glass_bench (frame), tvbench (content) | partly: `glass`, no dialog or panel frame |
| Toasts | 1 (`ToastStack` in `App`, tvbench wrapping painter) | `glass_bench_ui::toast::ToastStack` | glass_bench | adopted; waiting on glass_bench gap for multi line wrap |
| Empty and loading states | 8 call sites, 3 wordings | `ui::message`, `ui::skeleton_row` | glass_bench (painters), tvbench (copy) | yes: `message`, `message_fit`, `skeleton_row` |
| Settings rows | 1 row set | `settings_registry` into a `SettingsModel` drawn by `SettingsScreen`; paths and search on `glass_bench_core::settings::SettingsModel` | glass_bench (screen, row kinds, model), tvbench (registry, keys, categories, Sources cards) | yes |
| Row look | 1 theme | `ui::cinema_theme` and `ui::cinema_look` (the cinema theme plus glass rows); Settings builds its `Look` from them and sets no surface style; Live rows and the panel list rows paint through `ui::paint_row` and `ui::row_ink`, so surface, radius, focus ring and ink flip are the theme tokens | glass_bench (`glass_row_style`, `text_flip`), tvbench (`ui.rs`) | yes, `shared_row_look.rs` and the `shared-look` and `shared-row-surface` lint rules |

## Scroll

| File and function | State | Focus follow | Wheel and drag | Differs |
|---|---|---|---|---|
| `view_home/` `y_target`, `retarget`, `Surface::scroll` | `Tween` y plus one `Tween` per shelf x | `scroll_target` | own clamp, 0.12 s tween | horizontal per row, row chosen by `hits.row_at` |
| `view_library.rs` `poster_scroll`, `retarget`, `scroll` | `Tween` | `scroll_target` with `end_room` and `clearance` | own clamp | indicator track at fixed 260 |
| `view_search.rs` `retarget`, `scroll` | `Tween` | `poster_scroll` from Library | own clamp | no indicator |
| `view_details/` `y_target`, `scroll` | `Tween` x and y | `scroll_target` for the season rail only | horizontal only, vertical ignored | no indicator |
| `view_live/` `scroll`, step at line 970 | `Tween` | `scroll_target` | own clamp, remembers `last_focus_row` | uses `glass_bench_ui::ListMetrics` |
| `view_settings/` `scroll`, `glide_to` | `glass_bench_ui::ScrollState` | `scroll_target` passed to `ScrollState::scroll_to` | `ScrollState` wheel and clamp | glide speed is the same at any frame rate |
| `view_setup/`, `view_sources/` `step` | `Spring` in rows | `scroll_target` in row units, rounded | through `App::scroll_flow_list` | integer rows, copied code |
| `view_network/` `paint` | `first: usize` window | own rule: keep inside a window | through `scroll_flow_list` | no anchor rule |
| `view_scan/` `window_top` | `ListScroll` per column, newest first ages | `ListScroll::reveal` | extent clamp in the shared `Scroller` | none |
| `panel.rs` `paint_list` | none, recomputed per frame | `scroll_target` in row units | through `scroll_flow_list` | stateless |
| `info_panel.rs` `item_spans`, `paint_column` | `ListScroll` per column | `ListScroll::follow_span` | shared `Scroller` clamp, held lists snap to an item through `snap_down` | own indicator |
| `app/pointer_input.rs` `scroll_flow_list` | `list_drag` accumulator | turns drag into Up and Down keys | | a second wheel path for flows |

Duplicates: 11 scroll owners, 9 private wheel clamps, 4 different indicator tracks. The hover rule is carried by the `FocusVia` argument of `Surface::focus_at`; views that must not scroll on hover read it. Best base: `scroll_target` (table and property tests in `tv-core/src/scroll.rs`) for the anchor, `glass_bench_ui::list::ScrollState` for wheel, fling and glide. Tests: `scroll_anchor.rs`, `hover_scroll.rs`, `panel_touch.rs`.

## Focus and navigation

| Model | Files | Differs |
|---|---|---|
| `FocusGrid` with `FocusAnim` | home, library, search, details, settings, live | the shared model |
| private `sel: usize` with hand rolled Up and Down | channels, fixmatch, metadata, network, scan, setup, sources, tuner, `panel.rs` | no column memory, no `Align`, each clamps differently |
| `tv_core::setup::Keyboard` (a `FocusGrid` inside) | setup, sources, network, metadata, fixmatch | the keyboard's own grid |

Region focus (Menu, Content, Overlay) is owned once by `app/shell.rs`. Pointer focus enters through `Surface::focus_at` on top level screens, `Panel::focus_cell` on panels and `focus_at` methods with other signatures on network, sources and setup.

## Back handling

| Where | How Back is handled |
|---|---|
| home, library, search | the shared `FocusGrid` Back is ignored by the view; `App::go_back` sends the Menu focus (`Outcome::Back`) |
| settings | `SettingsView::back` leaves a picker or the rows for the category column |
| details | `DetailsView::back` starts the close animation |
| live | `LiveView::back` closes the panel, then the programme list, then leaves |
| tuner, metadata, fixmatch, logs, scan | `Panel::close_keyboard` then `Panel::back` (default `Close`), called once from `App::panel_back` |
| network | `NetworkView::close_keyboard` then `back()` steps pages, called from `App::go_back` |
| scan | `ScanScreen::back` stops a running scan, a second Back closes |
| setup, sources | `Event::Back` on the `tv_core` state machines, sent by `SetupView::back` and `SourceFlow::back` |
| player | `Controls::back` over `Overlay::back`: card, skip, menus, bar, then stop |
| shell | `App::menu_back`: Back in the Menu goes Home |

Every route ends in `App::go_back`, the one place that picks the topmost layer: player, setup, sources, network, panel, shell menu, details, then the page. Keys come in through `App::press(Key::Back)`, which calls it, and pointer and remote routes call `App::back_pressed`, which wakes the screensaver first.

Routes into Back: Escape and Backspace (outside a field) in `glass_bench_core::input`, the mouse Back and right buttons, the remote Back key (`app/remote.rs`), the edge swipe and the two finger tap (`glass_bench_core::input::Input`, every platform), the back pill (`glass_bench_ui::back_pill_for`, drawn by `App::paint_back_control`, the one caller, pointer mode only). The order "close the keyboard first" is written once per layer type (`close_keyboard`), and glass_bench `Surface::close_keyboard` lets a screen declare it.

Pushed views come from the code: `tests/registry::pushed_views` reads the `App` fields that hold a view, flow or the player, plus every `impl Panel for` and the live programme panel. `back_navigation.rs` names one test per member (11 members) and each runs Escape, Key, remote Back, pill click, mouse Back and right click, edge swipe and two finger tap (8 routes). The states keyboard open (network text entry), panel open (live programme panel, tuner, scan, logs, metadata, fix match) and playing (menus, info panel) have their own tests in the same file.

| Count | Before 2517 | After 2517 | Now |
|---|---|---|---|
| `Key::Back` in source files | 47 | 31 | 6 (the `App::press` route, a keyboard unit test, the bench key parser and stop loop, and two name matches `RemoteKey::Back` and `NamedKey::Backspace`) |
| `fn press` | 27 | 26 | 20 |
| `KeyName::Back` or `Escape` | 12 | 12 | 12 |

Six `fn press` functions only routed a key and are deleted: the `nav::Screen::press` declaration and its five forwarding impls on `HomeView`, `SearchView`, `LibraryView`, `LiveView` and `SettingsView`, which nothing called through the trait. The 20 that remain:

| Function | What it does |
|---|---|
| `Panel::press` | trait declaration, called once by `App::panel_key` |
| `App::press` | key down then up through the key repeater into `dispatch` |
| `HomeView`, `SearchView`, `LibraryView`, `LiveView`, `SettingsView` (`press`) | move focus in the view's own grid and activate the cell |
| `DetailsView::press` | rail and season focus with scroll to the focused child |
| `Overlay::press` | player bar, seek, menus and card focus |
| `NetworkView::press`, `SetupView::press`, `SourceFlow::press`, `Keyboard::press` | feed keys to a `tv_core` machine or on screen keyboard |
| `updates::press` | the updates row button |
| `TunerView`, `ScanScreen`, `LogsView`, `MetadataView`, `FixMatchView` (`Panel::press`) | list selection and activate inside one panel |

None of them handles Back any more. Each moves focus or activates in its own state, and no two repeat each other. Moving the grid ones onto a glass_bench `KeyMap` needs the activation logic to move into the grid, which is a separate glass_bench change.

`App::go_back` is one function over a hand written ladder of layers: player, setup, sources, network, panel, shell menu, details, then the page (settings, live, or the Menu focus for home, library and search). It becomes `router::back` on glass_bench `Surface` layers once those flows are Surfaces; `Surface::close_keyboard` already covers the network and panel keyboard step.

Routes into Back: Escape and Backspace (outside a field) in `glass_bench_core::input`, the mouse Back and right buttons, the remote Back key (`app/remote.rs`), the edge swipe and the two finger tap (`glass_bench_core::input::Input`, every platform), the back pill (`glass_bench_ui::back_pill_for`, drawn by `paint_back_control`, pointer mode only). The order "close the keyboard first" is written once per layer type (`close_keyboard`), and glass_bench `Surface::close_keyboard` lets a screen declare it.

Counts from `scripts/count-back.sh`: `Key::Back` in source files 47 to 31 to 6, `fn press` 27 to 26, `KeyName::Back` or `Escape` 12 unchanged. The `fn press` functions are real screen logic: each moves focus or activates inside its own view, and none repeats another. `Panel::press` and `nav::Screen::press` are the trait declarations.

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
| Touch slop before a drag | `Input`'s own `TOUCH_SLOP` | 1 |
| Edge swipe Back, two finger tap Back | `Input` (`set_width` from the paint size) | 1, every platform |
| Hit registry | `glass_bench_core::router::Hits` | 1, filled by each painter |
| Routing a command to the view | `glass_bench_core::router` | 1 |

Routing is `glass_bench_core::router` over `app/surfaces.rs`, which wraps setup, sources, network, panel and the page views as `Surface` layers. `hover`, `click`, `navigate`, `scroll`, `edit`, `submit`, `text_entry_active` and the caret geometry each exist once, in the router. The flows keep their own behaviour inside `Surface::focus_at`, `press`, `scroll` and `edit`: the hold flag is `Hits::hold_scroll`, `pointer_focus` follows `FocusVia`, and flow list scrolling is `Hits::scroll_rows` with the row pitch of the layer.

Fields that moved into glass_bench `Hits`: `FieldGeom` (caret edges, `display_index_at`), `set_field`, `field_geom`, `hold_scroll`, `follow_focus`, `held`, `row_at`, `first_row`, `items`, `tabs`, and the row scroller (`with_scroller`, `follow_rows`, `scroll_rows`, `step_rows`, `reset_rows`, `row_offset`). `Surface::edit` lets a screen react to an edit. The edge swipe and two finger tap live in `Input`.

## Lists, rows and cards

| Painter | Row height | Used by |
|---|---|---|
| `panel::paint_list` | `ROW_H` 92 | channels, tuner, metadata, fixmatch |
| `SettingsScreen` (glass_bench widgets) | widget pitch | settings rows and the Sources cards slot |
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
| Registry rows | `settings_registry.rs`, drawn by `SettingsScreen` from `view_settings/model.rs`; paths and search in `settings_rows.rs` on `glass_bench_core::settings::SettingsModel` | `tv_store::settings` keys in `config.db` |
| Metadata | `view_metadata/` own rows on `panel::paint_list` | `tv_store::settings::METADATA_*` |
| Network | `view_network/` own rows | the network helper, not config.db |
| Sources | `view_settings/sources.rs` and `view_sources/` | the sources store |

Stored keys (`tv_store::settings::DEFAULTS`): `audio`, `subtitles`, `deinterlace`, `render_scale`, `scroll_anchor`, `reduced_motion`, `high_contrast`, `key_hints`, `metadata_sources`, `metadata_threshold`, `metadata_paused`, `metadata_while_playing`, `metadata_budget`, `live_list_view`, `guide_background`, `guide_quiet`, `guide_only_idle`, `quality`, `safe_area`, `screensaver`, `hdr_output`, `log_level`. The phone remote keeps its pairing in `remote.json` beside config.db. Every row that changes a value stores it; `stored_settings.rs` restarts the app and checks.

The Metadata and Network panels keep their own row painters on `panel::paint_list`: their rows are actions with live status lines, not `Pref` values, so they stay off the Settings widget screen until the glass_bench row kinds cover status rows.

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
| `core::scroll::Scroller` | `view_live/`, `view_home/`, `view_library.rs`, `view_search.rs`, `view_details/`, `view_setup/`, `view_sources/`, `view_network/` and `panel.rs` `paint_list` (offset, wheel, drag, timed glide, reduced motion, extent clamp) through `ui::scroller()`, `ui::wheel_glide()` and the per list scroller in `router::Hits` | glass_bench now has `set_insets`, `set_end_room_when_short`, `trailing_for` and the theme `scroll_anchor`. tvbench still wraps the screen lists with `tv_core::scroll::ScrollSpec::screen`; moving them to the insets is open | `Surface::scroll` in each view; `scroll_walk.rs` walks every row |
| `ScrollState` | none: the Settings list scrolls in the widget `Ui` with the theme anchor and `set_end_anchor` | | |
| scroll indicator | `PageSurface::scroll_bar` returns the view's `Scroller` and a track; `app/pointer_input.rs` paints it with glass_bench_ui `scroll_bar` and `bar_fade`; flow panels use `paint_list_scroll_bar` | glass_bench_widgets `Tree::scroll_indicator` (widgets/src/tree.rs 601) and `Ui::indicator_geometry` (widgets/src/ui.rs 459) need the list built in the widgets `Tree` with a target id; home, library and live paint with `Painter`, so they cannot hold that node. `scroll_bar` and `bar_fade` (ui/src/scroll_view.rs) use the same `Scroller::thumb`, the same `bar_hold` and `bar_fade` tokens as `Ui::fade_alpha` (ui.rs 589). Settings is the one Tree screen and still draws through the shared scroller. Drag and page click on the thumb exist only in the Tree indicator | `page.rs` |
| `Scroller` | `info_panel.rs`, the player menus and `view_scan/` through `list_scroll::ListScroll`, which `pointer::Hits` also uses for flow lists (follow, reveal, hold, wheel glide, touch drag, extent clamp) | none open for these | `scroll_clamp.rs` covers every file that owns a scroller |
| `Gesture::Drag` | flow lists scroll by `Hits::scroll_rows` (wheel glide, touch drag), no longer Up and Down presses | none | `app/pointer_input.rs` |
| `ScrollState::follow_focus` | not used | it keeps the row inside a margin; tvbench uses the anchor rule `scroll_target`, so the anchor has to be computed outside and passed to `scroll_to` | `view_settings/` `paint` |
| `segmented_control` | `view_live/` `paint_chips` with `Overflow::Scroll` and no track | none | `live_chips_layout.rs` |
| `scroll_thumb` | `ui::row_scroll_thumb` for the Sources editor and Setup lists, the private track and knob deleted | none | `view_sources/paint.rs`, `view_setup/paint.rs` |
| `panel_frame`, `dialog` | not adopted | glass_bench needs a column panel frame, `column_frame(area, spec) -> ColumnFrame`. Fields: `x` and `width` from the screen column (the column is `col_w` capped at 1500, left aligned at `col_x`, not centred); `title` (52 px bold, baseline 130 below the top safe line) and `sub` (28 px regular, 198 below) as one line each, ellipsised to the width; optional `header_meter` (a 4 bar signal meter plus a 24 px label, right aligned on the title row, label width `min(460, 0.55 * width)`); `list` rect starting 262 below the top safe line and ending 70 above the bottom, glass with radius 40 and dark 0.25, 12 px inner pad; row pitch 88 with row height 76 (Metadata, Channels, Logs, Tuner) or 104 and 92 (Network, Sources), each row a title (30 px bold), an optional detail line (22 px), a right aligned value (28 px bold, width `min(300, 0.3 * width)`) and an optional 4 bar meter at the right edge; the selected row is a paper filled pill of radius 36 with ink text; dim rows (alpha 0.45) and bad rows (error colour) as row states. Behaviours: visible row count is `clamp(floor(room / pitch), 2, 14)`; the first row follows the selection by the anchor rule (`scroll_target` in row units, rounded, clamped to `len - shown`); the frame reports `shown` and registers one hit rect per row clipped to the list rect for pointer and touch; an empty list paints a message at the list top; the scroll thumb comes from `scroll_thumb`; at 360 wide the column is the full safe width and the value column drops under the title when it would take more than a third of the row. The keep or revert page in Network and the install confirm in Settings are a page and a row state, not modal dialogs, so `Dialog` has nothing to replace until they become modal | `panel.rs` `paint_list`, `view_network/` `paint_list` |
| `slider`, `stepper` | nothing to replace | tvbench has no slider; volume, delay and sizes are choice rows | |
| `message`, `message_fit`, `skeleton_row`, `card` | already used through `ui.rs` | none | |

## Role members left in the duplicate baseline

Each row names the glass_bench function with the nearest job and the one difference that keeps the tvbench function.

| tvbench function | glass_bench function | Difference |
|---|---|---|
| `app/pointer_input.rs` `hover` | `router::hover` | it is the caller: it first sends player hover to the overlay and the menu hit to the shell, then calls `router::hover` |
| `programme_card.rs` `paint_card` | `glass_bench_ui::card` | `card` is a poster tile with art and corner pills; this is a text card of channel logo, programme title and times |
| `view_settings/frame.rs` `paint_card` | `Tree::button`, `Tree::row` in glass_bench_widgets | it builds the five button row of a source card inside the glass_bench tree; no glass_bench source card exists |
| `view_sources/paint.rs` `paint_card` | `glass_bench_ui::card` | a pick card with a device icon fetched by URL and three text lines, no poster art |
| `view_live/paint.rs` `paint_chips` | `segmented_control` | it is the caller: it builds the segments and state for the group chips and then calls `segmented_control` |
| `view_live/paint.rs` `paint_chip` | `glass_bench_ui::pill` | draws the focused chip as a lit pill with the label inside the segmented row; `pill` has no focus state |
| `view_live/paint.rs` `paint_entry` | none | the channel number typed on the remote; glass_bench has no numeric entry overlay |
| `view_setup/paint.rs` `paint_entry` | `osk::paint_keys` (tvbench), `glass_bench_ui::keyboard` | uses `osk::paint_keys` for the keys; the side panel with the sub text is the only own part |
| `view_live/paint.rs` `paint_list`, `live_paint.rs` `paint_list_row` | `list_view`, `ListMetrics` | a channel list row with logo, number, programme and progress; `list_view` draws columns of text cells |
| `view_network/paint.rs` `paint_list`, `view_sources/paint.rs` `paint_list` | `list_view` | heading and status panel, then the shared `flow_list::paint_flow_rows`; only the heading and status differ per flow |
| `tv-core/src/epg.rs` `scroll_to_now` | none | a method of the programme guide model, no glass_bench guide model exists |

## Screens that break the written rules

| Screen | Rule | What happens |
|---|---|---|
| Network, scan, setup, sources, panels | the shared anchor rule for long lists | network and scan keep their own window rules |
| Search, details | every scrolled screen shows a scroll indicator to the pointer | no indicator |
| Panels, network, setup, sources | a finger drag scrolls the list | a drag is turned into Up and Down presses, one per row pitch |
| Edge swipe Back | the same on every platform | the same: `Input` reads touch events on every platform |
| Text entry | Back from a text field first closes the keyboard | true for network, metadata, fixmatch; search leaves for the Menu with the query kept |
