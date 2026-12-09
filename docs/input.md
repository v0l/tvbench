# Keyboard input

A keypress can reach the launcher from two places: the window (winit, under cage or a desktop compositor) and the raw devices in `/dev/input` (read in kiosk mode, with `TVBENCH_EVDEV`, and always on the direct display). `crates/tv-app/src/device_input.rs` decides which one owns the keyboard, in the pure function `keyboard_owner`.

| Situation | Owner |
|---|---|
| Direct display, no compositor | Device |
| No device reader (desktop window) | Window |
| Device reader and the window is focused or has delivered a key | Window |
| Device reader and the window is not focused and has delivered no key | Device |

The owner is the only source of text. When the window owns the keyboard, device text and device key repeats are dropped. A keyboard plugged in later follows the same rule because ownership depends on the window, not on the device.

Key down and up events from both sources still pass through `Dedup`, so a button seen twice inside `DEDUP_SECS` reaches the app once. This only covers keys such as the remote OK button, which only a device reports.

An input method commit and key text for the same string in one turn insert once.

Tests: `crates/tv-app/tests/single_text_owner.rs` drives the real search field with both sources reporting the same press.
