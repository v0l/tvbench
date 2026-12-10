# Settings

Settings is a two pane screen. The left column lists the categories, each with an icon, a title and a one line summary of its current state (for example `System default, stereo` under Audio). The rows of the selected category sit on the right, and a help strip at the bottom shows the text of the focused row. At phone width the same layout scales down with the window, the column stays on the left.

## Registry

Rows are data in `settings_registry.rs`: a `Category { id, title, icon, help, rows }` holds `Row { id, kind, visible_if }`. `visible_if` reads a `Context` (a phone remote exists, a tuner source exists, OS updates are available, a restart is pending, the display link is readable) and replaces scattered conditions. A category with no visible row is not listed, except Sources.

Tests fail when a `Pref` has no category, appears twice, or sits in a category a person would not look in.

## Categories

| Category | Rows |
|---|---|
| Sources | each source with Edit, Test, Disable, Move up, Remove, and Add source |
| Video and display | Quality, Render scale, Reduced motion, High contrast, Safe area margin, HDR output, Display link, Screensaver |
| Audio | Audio output, Test sound, Speakers, Volume, Mute, Audio delay, Receiver, Passthrough |
| Subtitles | size, plate, opacity, position, delay |
| Live TV | Live TV, Tuner, Scan for channels (with a tuner source) |
| Network | Network |
| Metadata | Metadata services, per source mode, keys, Test, confidence, cache, attribution |
| Remote and CEC | Phone remote, HDMI control, HDMI input, Key hints |
| Updates | Updates, and the OS update rows when available |
| System | System, Benchmark |

## Keys

Up from the category column or from a row reaches the menu. Right or Select on a category moves into its rows, Escape from a row returns to the category column, Escape from the column goes back to the menu. Left and Right on the menu switch pages. Each category remembers its focused row. A long category scrolls with the shared scroll rule.

## Audio output

On a desktop with a sound server the first choice is `System default`, shown with the name the server reports for the default sink. The next choices are each sink the server lists, read with `pw-dump`. Test sound plays a one second tone through the chosen output, says `You should hear a tone`, and shows the sink error text when the output does not open. Rules for what the player opens are in [player.md](player.md) and [audio.md](audio.md).
