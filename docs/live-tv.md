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

A programme card (logo, number and name, the current programme with a progress bar, start and end times and the time left, then the next programme) is drawn above the player controls whenever the controls are visible, and alone for three seconds when a live stream starts and on Up or Down. Both come from one function, `live::programme_info`, fed by `PlayingGuide`: the cached guide for the playing channel, reloaded when the guide worker or the now and next read from the playing stream adds events. The card says Reading the guide... while that is running and No guide data for this channel only when it has finished with nothing. Times use the TOT offset stored in the tuner book. The programme rolls over at its end time without a key press. An end time that is missing shows only the start and no bar. Radio channels show the same lines, always, on the radio screen.

The Info key, the Info chip, Select on the zap card and a tap on the card open the programme panel: the description of the current programme, the next one and the one after. Back, Escape, the Back button in the panel and a tap outside close it, and the Info key again closes it. A Playback tab beside it holds the playback info panel.

## Playing from the grid

Select on a channel name or on the programme on now plays the channel. Select on a future programme opens a panel with the title, time, description and Play channel now (no record or remind: the tuner has neither). Select on a past programme toasts that it is over, and when it is on the channel just played the focus also moves to that channel's programme on now. The focus follows the clock (`EpgModel::following`): it is true when the view is built, when the user focuses a programme on now or the channel name, and after a Now jump, and it turns false when the user moves in time with Left or Right or scrolls the time axis. While it is true every clock tick keeps the focus on the programme on now, so a programme ending while the page is open or while a channel plays never leaves the focus on a finished cell. Back from playback focuses the row of the channel that was playing last (after a zap inside the player, the zapped channel). A cell the user moved to in time stays where it is, and Select on it says it is over. Tab switches between the grid and the list, keeps the focused channel and is remembered in the settings store (`live_list_view`). Phone width is the list with now and next per channel.

## Background guide

A worker in the app steps through the transponders that carry the channels, one tune at a time, with no key press, through `Live::background_guide_step`. Dwell per transponder is 12 s: ETSI TR 101 211 section 4.4.1 asks for EIT schedule sections at least every 10 s on satellite and cable (present and following every 2 s, TDT and TOT every 30 s), so 10 s plus a fifth. Now and next on the tuned transponder uses 3 s (2 s repeat plus half). Order: channels given first, recently watched, favourites, then the biggest transponder. Progress is stored in the `guide_state` table of `library.db` and the events in its `events` table (at most 600 per service, so a week of programmes at a few minutes each stays bounded), so a restart resumes and the grid is full at start. Clear cache empties both. The worker yields at once when a stream starts and resumes when it stops. When a channel is tuned the transponder is read once more for now and next. The status line reads Guide updating, N of M transponders, and rows without events say No guide yet, loading. Settings, Live TV has Guide in the background, quiet hours and only when idle (settings `guide_background`, `guide_quiet`, `guide_only_idle`).

Where a source has its own guide the background worker never writes it. A tuner with an XMLTV `path` answers those services from XMLTV and leaves out of the visit order every transponder whose services XMLTV all covers, so only the missing ones are read from the air. Jellyfin and Emby answer from `/LiveTv/Programs` and IPTV from its XMLTV file; neither has a background step (`background_guide_step` is unsupported for them) and tests pin that. HDHomeRun and local DVB tuners have no guide of their own beyond the air, so they use the same worker. A SAT>IP source without an XMLTV file has only the air guide.

## Radio services

A service the book marks as radio (PMT with audio streams only, SDT type radio) is offered as `Stream::audio_only`. The video player needs a video stream. `Playback` therefore calls `Player::start_audio_only`, and `LuminaPlayer` runs `radio_player::RadioCore`: the audio pipe alone (FFmpeg demux and decode into the ALSA output) with a level meter (`AudioReading`: decoded frames, rms, peak). The app paints `radio_screen` instead of video: the logo tile, station name, now and next from the guide, a level meter driven by the measured rms, and the signal row. The info panel shows Container MPEG-TS, the audio codec and bitrate, and Video as none, audio only. Page Up and Page Down zap between radio services only, TV zaps between TV only, Back leaves as for TV.

The pids asked of SAT>IP for a radio service are PAT, SDT, EIT, the PMT, the PCR and the audio pid (`tuner::scan` test with the recorded RTE Radio 1 PMT). Tests: `tests/radio_live.rs` (journey with the audio sink counters and stills, plus the old path as the red proof), `tests/real_radio.rs` (ignored, real minisatip: set `TVBENCH_REAL_SATIP` and `TVBENCH_REAL_SCAN`).
