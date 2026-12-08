# Navigation

One structure for every screen. The code is `tv_app::nav` (the tree and the `Screen` trait) and `tv_app::app::shell` (the regions and the menu).

## The tree

| Destination | Screen | Level |
|---|---|---|
| Search | search view | top level |
| Home | home view | top level |
| Movies | library view | top level |
| Shows | library view with the All shows, Series and Anime filters | top level |
| Library | library view | top level |
| Settings | settings view | top level |
| Details | details view | pushed |
| Player | player and its overlay | pushed |
| Setup | first boot setup | pushed |
| Sources | add or edit a source | pushed |

`Destination::ALL` lists the top level screens and `PUSHED` the pushed ones. The conformance test in `tv-app/tests/navigation.rs` walks both lists, so a screen that is added to them without reaching the menu fails the build.

## Regions

Focus lives in exactly one region: Menu, Content or Overlay. The menu is drawn by the shell above every top level screen at the same place. No screen has a tab row of its own. A pushed screen is an Overlay and has no menu.

## Keys

| Where | Key | Result |
|---|---|---|
| Content, first row | Up | focus moves to the Menu, on the tab of the current destination |
| Content | Back | focus moves to the Menu |
| Menu | Left, Right | move between tabs, wrapping |
| Menu | Select | switch destination, focus stays in the Menu |
| Menu | Down | focus returns to the content, on the cell it had |
| Menu | Back | go to Home, focus stays in the Menu. On Home nothing happens |
| Menu | Up | nothing |
| Overlay | Back | close it and return to the screen that opened it |
| Overlay | Up | stays inside the overlay, never reaches the menu |

A screen answers a vertical move it could not make with `Outcome::FocusMenu`. The shell handles it, so a screen cannot strand the focus.

## Memory

| What | Remembered |
|---|---|
| Menu | the tab, which is the current destination |
| Each top level screen | its row and column, restored when the user comes back |
| Library filter | the chosen filter, restored with the screen |
| Details | the card that opened it, restored on Back |

## Pointer and touch

Tapping a tab focuses the Menu on it and switches. Tapping or hovering a cell moves focus to the Content. The phone remote and the keyboard send the same keys, so Up from the content reaches the menu the same way.
