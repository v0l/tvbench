# UI guide

The rules for any change to a tvbench screen. [ui-audit.md](ui-audit.md) lists where each concern lives today; this file says what a change must do.

## Before you start

1. Load the frontend design skill (`load_skill frontend-design`) and follow its plan, build and critique passes.
2. Find the component you will reuse in the module map below. A new screen composes existing parts; it does not write its own scroll, key handling, text input or hit testing.
3. If the part you need is generic (scroll, focus, Back, key maps, gestures, text fields, list rows, settings row kinds), it belongs in glass_bench. Ask for it there; do not write a private copy in tvbench.

## Where things live

| Concern | Owner |
|---|---|
| Focus grid, key repeat | `glass_bench_core::focus` (`FocusGrid`, `KeyState`) |
| Input classification: tap, drag, wheel, fling, long press, text edits | `glass_bench_core::input::Input` |
| Text field model | `glass_bench_core::text_field::TextField` |
| Anchor scroll rule | `tv_core::scroll::scroll_target` |
| Region focus, the menu, the back pill | `crates/tv-app/src/app/shell.rs`, `app/pointer_input.rs` |
| Hit registry | `crates/tv-app/src/pointer.rs` `Hits` |
| Cards, buttons, pills, messages, skeletons | `crates/tv-app/src/ui.rs` over `glass_bench_ui` |
| Settings rows and categories | `crates/tv-app/src/settings_registry.rs` |

## Checklist for every UI change

- Reuse the shared scroll, focus, text field and components. No new scroll offset, key handler, text input or hit test in a view.
- No colours, sizes or spacing invented in the screen: take them from the theme and the layout.
- Back works by key, remote, pointer (the back pill) and touch on every pushed screen.
- The screen has an empty, a loading and an error state.
- The state layout check (`crates/tv-app/tests/state_layout.rs`) and the Back check (`crates/tv-app/tests/back_navigation.rs`) cover the new screen.
- Stills read at 1280x720, 1920x1080, 3840x2160, 390x844 and 412x900, rendered with both `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json` and `__EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent` so the software renderer is used.
- A test for every rule the change relies on.
