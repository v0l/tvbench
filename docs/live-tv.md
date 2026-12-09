# Live TV screen

Live is a top level destination in the menu bar, between Library and Settings. Code: `tv-core/src/epg.rs` (the pure model), `tv-app/src/view_live.rs` (state, keys, background jobs), `tv-app/src/live_paint.rs` (geometry and drawing).

## Layout

| Width | View |
|---|---|
| wide | A chips row on top, a time header, the channel column (number, logo tile or initials, name, transponder, lock or HD badge, star) with programme blocks sized by duration to its right, a NOW line, and a detail strip for the focused programme: title, time and length, percent through, genre and rating, the extended description, and for the focused channel its number, transponder and signal |
| phone (stacked) | The channel list only: big rows with now and next and a progress bar. Select opens the programme list of that channel, Back returns, Select on a programme tunes |

The chips are All, Favourites, TV, Radio, HD, Free to air and Encrypted, then Refresh guide and Channel list (wide screens can switch to the list view). Groups from the stream are not read yet.

## Keys

| Key | Action |
|---|---|
| Left, Right | move across the programmes of the focused channel, scroll time at the window edges |
| Up, Down | move across channels, Up from the first channel reaches the chips and then the menu |
| Page Up, Page Down | a page of channels |
| digits | type a channel number, the first channel at or above it gets the focus, the entry clears after two seconds |
| Select | tunes the channel (an encrypted one shows why it cannot) |
| long Select, `f` | toggle favourite, stored in the channel book |
| Back | the menu |

The focused channel sits on the shared scroll anchor line (`tv_core::scroll`).

## Model

`EpgModel` holds the channels, the events, the visible window, the group filter and the focus. Events are sanitised so the blocks of one channel never overlap. Moving between channels picks the block overlapping the focus time, a gap snaps to the next block, a channel without guide is one No guide data block. The property test walks random key sequences and asserts blocks never overlap and the focus is always on a block.

## Data and the tuner

The list is virtualised with `glass_bench_ui::ListMetrics`: only visible rows plus one are built and painted. Opening the screen reads the channel list and then the guide of the visible batch from the on disk EIT cache (`Live::guides`, one request per batch), so it opens at once and fills in. `Refresh guide` and an automatic refresh when the screen has been idle for 20 seconds (at most every 30 minutes) call `Live::refresh_guide` for the channels around the focus: one tune per transponder, one at a time, so a one frontend box is never asked for two. The refresh is cancelled the moment a stream starts, never started while one runs, and refused when every frontend is in use.

A channel banner (number, logo, name, now and next with progress) shows for three seconds when a live stream starts and on Up or Down in the player.
