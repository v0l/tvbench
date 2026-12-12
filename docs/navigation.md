# Navigation

One navigation structure for the whole app. The top menu belongs to the shell (`App`), not to a screen. Code: `tv-app/src/nav.rs` (the tree, `Region`, the `Screen` trait) and `tv-app/src/app/shell.rs` (focus regions, memory, drawing the menu).

## The tree

| Destination | Menu label | Kind | Screen |
|---|---|---|---|
| Search | Search | top level | `SearchView` |
| Home | Home | top level | `HomeView` |
| Movies | Movies | top level | `LibraryView` |
| Shows | Shows | top level | `LibraryView` |
| Library | Library | top level | `LibraryView` |
| Live | Live | top level | `LiveView` |
| Settings | Settings | top level | `SettingsView` |

| Pushed screen | Opened from | Menu shown | Back |
|---|---|---|---|
| Details | any card or hero button | no | returns to the card that opened it |
| Player | Play | no | closes menus, then stops and returns |
| Sources editor | Settings | no | leaves the editor |
| Setup | first boot | no | steps back in the flow |

`Destination::ALL` is the table the conformance test walks, so a new top level screen is tested as soon as it is added.

## Regions

Focus lives in exactly one region: Menu, Content, or Overlay (a pushed screen is up). Every top level screen draws the same menu bar at the same place, from the shell.

## Keys

| Key | In content of a top level screen | In the Menu | In a pushed screen |
|---|---|---|---|
| Up | moves up, and from the first row moves focus to the Menu on the current tab | nothing | moves up, stops at the top |
| Down | moves down | returns to the content, on the remembered cell | moves down |
| Left, Right | moves in the row | moves between tabs (wraps) | moves in the row |
| Select | acts on the cell | switches destination, focus stays in the Menu | acts on the cell |
| Back | focuses the Menu | on Home nothing, elsewhere goes Home and stays in the Menu | closes the screen |

## Memory

| What | Remembered |
|---|---|
| Menu | the tab, which is the current destination |
| Each top level screen | its row and column, restored when you come back to it |
| Library filter bar | the chosen filter, restored with the cell |
| Details | the card that opened it gets the focus back |

Pointer and touch: tapping a tab moves region focus to the Menu, tapping a card moves it to the Content.

Hover never scrolls. Pointer move and hover only change the highlight; the offset of any list, panel or menu changes only on the wheel, a touch drag, a scroll bar drag, a key or an explicit click. The player panels hold their offset (`list_scroll::ListScroll`) until the next key. `scripts/check-ui-rules.sh` refuses a scroll call from a hover handler.

Scrolling comes only from the mouse wheel, touch drag, page keys and keyboard focus moves. Moving the pointer over a row focuses it but never scrolls the list: `Env::pointer_focus` is set while the pointer moves focus, and every view skips its scroll to focus step then. A click focuses and activates without recentring. The next key press scrolls from the focused row as before. Every scrolled list follows the anchor rule `tv_core::scroll::scroll_target`; Settings glides on `glass_bench_ui::ScrollState`, the other screens on a timed `Tween`, so no scroll speed depends on the frame rate.

The anchor rule at both ends: the first rows sit where the page lays them out until their centre passes the anchor line (0.38 of the list height by default), so the top of the page is never pushed down. From then on the focused row centre stays on the line, down to the last row: `ScrollSpec::new(content, view, anchor).end_at_anchor()` gives every full screen list `view * (1 - anchor)` of end room past its content. A list that fits its view does not scroll at all, so a row on such a page keeps the place the layout gave it and cannot sit on the line (the Details buttons and the Search keys are examples; the Details rail and the Search results do scroll and sit on the line). Home is the exception: it also scrolls a short page so the last shelf still reaches the line. Framed panels (setup, Add source, `panel.rs` lists) scroll whole rows inside a fixed window and stop at the last row.

## Deep links into Settings

`App::open_settings("category/row")` opens Settings from any screen with that row focused, for example `video/hdr-output`. The paths come from `settings_rows.rs` and are listed in [settings.md](settings.md).

## Remote

The phone remote sends the same keys, so Up from a filter reaches the Menu the same way.
