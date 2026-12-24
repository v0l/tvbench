# Settings structure

How the Settings rows are grouped, what each row looks like and why. The registry in `crates/tv-app/src/settings_registry.rs` is the one source: this page and the registry list the same categories, and a test checks that.

## Categories

Grouped by what a person is looking for, not by the module that owns the code. Seven categories. On a build without the `os` feature Remote and network holds only Phone remote, and is listed while the phone remote runs.

| Category | Sections | What a person comes here for |
|---|---|---|
| Sources | Your sources, Live TV, Programme guide, Posters and details, Other devices | add or fix a server, folder or tuner, the channel screens, the guide, metadata services, copying sources between devices |
| Picture | Rendering, Video, Screen | how the picture looks and fits the TV |
| Sound | Output, Level, Receiver | where the sound goes and how loud |
| Subtitles | Text, Placement and timing | how subtitles look and when they show |
| Accessibility | one section, no heading | motion, contrast and the key hints at the bottom |
| Remote and network | Remote, TV control, Network | phone remote, and with the `os` feature HDMI CEC, Wi-Fi and address |
| System and updates | Updates, About, Power, Remote access, Diagnostics, Developer | app and system updates, version, benchmark, SSH, logs, cache |

Rules the registry tests hold:

- Every row sits in exactly one category and one section.
- A category has at least three rows on the box (the `os` build with a remote and a tuner). Two exceptions: a hub (Sources, whose first section is the source cards), and a category whose other rows the build removes with the `os` feature (Remote and network keeps only Phone remote without it).
- Row labels are unique across the whole registry, so search and deep links never land on two rows.
- A category with one section shows no section heading. A section with no visible row is not drawn, nor is its heading.
- A category with no visible row is not listed (Remote and network on a build without `os` and with no phone remote).

Why seven and not eleven:

- Playback (two deinterlacing rows) was the same question as Picture: how the video is prepared before it is shown.
- Metadata and Live TV were links and guide options for sources. They are sections of Sources, next to the sources they act on.
- Network alone was one link. Phone remote, CEC and Network are the ways the box talks to other devices.
- Updates without the `os` feature was one row. Updates, version and diagnostics answer the same question: what is this box running and is it healthy.
- Reduced motion, High contrast and Key hints are how the interface is read, not how the film looks.


## Row kinds

| Kind | Looks like | Select does | Used for |
|---|---|---|---|
| Toggle | switch on the right | flips it | on or off values |
| Choice | segmented control with every option; at phone width the options wrap under the label | picks the focused option, Left and Right move along | two to five fixed options |
| Picker | current value and a chevron | opens a list of options, Back returns | six or more options, or a list that changes (audio outputs) |
| Number | slider with the value beside it | Left and Right step | a range with a step |
| Open | chevron and a live hint of the destination (`Connected`, `12 channels`) | opens the screen | another screen |
| Action | a verb in the value slot (`Play`, `Clear`, `Check now`) | runs it, a toast reports | one shot actions |
| Info | dim value and a second line of detail, not focusable | nothing; it refreshes when its page opens | read only state |

No row cycles blind through hidden values, no row shows the word Open, and an Info row never takes focus.

## Every row

Old is the category before this change. Shown when: always, `os` (built with the feature), tuner (a tuner source exists), remote (the phone remote runs), updates (OS updates are available), reboot (an OS update waits for a restart), link (the HDMI link record is readable). Stored keys do not change: a settings store written by the old build loads into the new one unchanged.

| Row | Pref | Old | New | Section | Kind | Shown when | Stored as |
|---|---|---|---|---|---|---|---|
| Channels | `LiveTv` | Live TV | Sources | Live TV | Open | tuner | not stored |
| Tuner status | `TunerStatus` | Live TV | Sources | Live TV | Open | tuner | not stored |
| Scan for channels | `TunerScan` | Live TV | Sources | Live TV | Open | tuner | not stored |
| Guide in the background | `GuideBackground` | Live TV | Sources | Programme guide | Toggle | tuner | `guide_background`, bool |
| Guide quiet hours | `GuideQuiet` | Live TV | Sources | Programme guide | Choice: Off, 18 to 23, 22 to 07 | tuner | `guide_quiet`, index 0 to 2 |
| Guide only when idle | `GuideIdle` | Live TV | Sources | Programme guide | Toggle | tuner | `guide_only_idle`, bool |
| Metadata services | `Metadata` | Metadata | Sources | Posters and details | Open | always | not stored |
| Share sources | `ShareSources` | Sources | Sources | Other devices | Open | builds with sharing (desktop, webOS) | the paired devices, in `share/` in the config directory |
| Quality | `Quality` | Video | Picture | Rendering | Choice: Auto, High, Medium, Low | always | `quality`: `auto`, `high`, `medium`, `low` |
| Render scale | `RenderScale` | Video | Picture | Rendering | Choice: Auto, 100, 75, 50 percent | always | `render_scale`: null for Auto, or 1.0, 0.75, 0.5 |
| Deinterlacing | `Deinterlace` | Playback | Picture | Video | Choice: Off, Auto, Always | always | `deinterlace`, field `mode` |
| Deinterlacing quality | `DeinterlaceQuality` | Playback | Picture | Video | Choice: Automatic, Motion adaptive, Bob | always | `deinterlace`, field `quality` |
| Match refresh rate | `RefreshMatch` | Video | Picture | Video | Choice: Off, Auto, Always | `os` | `refresh_match`, `"Off"`, `"Auto"` or `"Always"` |
| Display link | `Display` | Video | Picture | Video | Info | `os`, link | not stored |
| Safe area margin | `Overscan` | Video | Picture | Screen | Number: 0 to 5 percent, step 1 | always | `safe_area`, whole percent 0 to 5 |
| Screensaver | `Screensaver` | Video | Picture | Screen | Choice: Never, 1, 5, 15, 30 min | always | `screensaver`, index 0 to 4 into those minutes |
| Style | `Style` | none | Picture | Screen | Choice: Cinema, Flat, Neon | always | `style`, the glass_bench look preset applied to `crates/tv-app/theme/tvbench.toml` |
| Audio output | `Audio(Output)` | Audio | Sound | Output | Picker | always | `audio`, field `output`: a sink name or `auto` |
| Speakers | `Audio(Channels)` | Audio | Sound | Output | Choice: Auto, 2.0, 5.1, 7.1 | always | `audio`, field `channels`: `auto`, `2.0`, `5.1`, `7.1` |
| Test sound | `Audio(TestSound)` | Audio | Sound | Output | Action: Play | always | not stored |
| Volume | `Audio(Volume)` | Audio | Sound | Level | Number: 0 to 100 percent, step 5 | always | `audio`, field `volume`, percent |
| Mute | `Audio(Mute)` | Audio | Sound | Level | Toggle | always | `audio`, field `mute`, bool |
| Audio delay | `Audio(Delay)` | Audio | Sound | Level | Number: minus 500 to 500 ms, step 50 | always | `audio`, field `delay_ms`, ms |
| Audio output preference | `Audio(Preference)` | Audio | Sound | Level | Picker: Auto, Prefer decoded PCM, Prefer passthrough | always | `audio_output_preference`: the label, default `Auto` |
| Audio language | `Audio(Language)` | Audio | Sound | Level | Picker: Auto, then every language with a two letter code, by name | always | `audio_language`: the two letter code or `auto`, default `auto` (the system language) |
| Receiver | `Audio(Receiver)` | Audio | Sound | Receiver | Info | always | not stored |
| Passthrough | `Audio(Passthrough)` | Audio | Sound | Receiver | Info | always | not stored |
| Subtitle size | `Subtitle(Size)` | Subtitles | Subtitles | Text | Choice: 32, 38, 44, 52, 62 px, the labels the screen shows today | always | `subtitles`, field `size_index`: an index 0 to 4, not a size. The px are text heights at the 1080 design size, not dp |
| Subtitle plate | `Subtitle(Plate)` | Subtitles | Subtitles | Text | Toggle | always | `subtitles`, field `plate`, bool |
| Plate opacity | `Subtitle(Opacity)` | Subtitles | Subtitles | Text | Choice: 0, 25, 50, 75, 100 percent | always | `subtitles`, field `opacity_index`, index 0 to 4 |
| Subtitle position | `Subtitle(Position)` | Subtitles | Subtitles | Placement and timing | Choice: Bottom, Slightly raised, Raised, High | always | `subtitles`, field `position_index`, index 0 to 3 |
| Subtitle delay | `Subtitle(Delay)` | Subtitles | Subtitles | Placement and timing | Number: minus 10 to 10 s, step 0.1 | always | `subtitles`, field `delay_tenths`, tenths of a second, minus 100 to 100 |
| Reduced motion | `ReducedMotion` | Video | Accessibility | none | Toggle | always | `reduced_motion`, bool |
| High contrast | `HighContrast` | Video | Accessibility | none | Toggle | always | `high_contrast`, bool |
| Key hints | `KeyHints` | Remote | Accessibility | none | Toggle | always | `key_hints`, bool |
| Phone remote | `Remote` | Remote | Remote and network | Remote | Open: code to scan | remote | not stored |
| HDMI control (CEC) | `CecWake` | Remote | Remote and network | TV control | Action: Wake the TV | `os` | not stored |
| HDMI input | `CecActive` | Remote | Remote and network | TV control | Action: Switch the TV here | `os` | not stored |
| Wi-Fi and address | `Network` | Network | Remote and network | Network | Open | `os` | not stored |
| App update | `Updates` | Updates | System and updates | Updates | Action: Check now | always | not stored |
| Check for updates | `OsCheck` | Updates | System and updates | Updates | Action | `os`, updates | not stored |
| Install updates | `OsInstall` | Updates | System and updates | Updates | Action | `os`, updates | not stored |
| Restart to finish | `OsRestart` | Updates | System and updates | Updates | Action | `os`, updates, reboot | not stored |
| Install security updates automatically | `OsSecurity` | Updates | System and updates | Updates | Toggle | `os`, updates | the system's unattended upgrades setting, not in `config.db` |
| Last update result | `OsResult` | Updates | System and updates | Updates | Info | `os`, updates | not stored |
| Version | `Version` | none | System and updates | About | Info | always | not stored |
| Donate with Bitcoin | `Donate` | none | System and updates | About | Open | always | not stored |
| Source code | `SourceCode` | none | System and updates | About | Open | always | not stored |
| Licences | `Licences` | none | System and updates | About | Open | always | not stored |
| About this box | `System` | System | System and updates | About | Info | always | not stored |
| Power supply | `Power` | System | System and updates | About | Info | `os` | not stored; per boot history in `power-boots.txt` in the diag dir |
| Benchmark | `Benchmark` | System | System and updates | About | Info | always | not stored |
| Power | `PowerMenu` | System | System and updates | Power | Open | `os` | not stored |
| Turn off with the TV | `StandbyFollowsTv` | System | System and updates | Power | Toggle | `os` | `standby-follows-tv` file in the config directory, read by `tvbench-cec` |
| SSH | `Ssh` | System | System and updates | Remote access | Toggle | `os` | `ssh/enabled` in the data directory, acted on by `tvbench-ssh-switch`; refused from the phone remote; turning it off keeps the keys |
| SSH connection | `SshDetails` | System | System and updates | Remote access | Open | `os` | not stored |
| Logs | `Logs` | System | System and updates | Diagnostics | Open | always | not stored |
| Clear cache | `ClearCache` | System | System and updates | Diagnostics | Action: Clear | always | not stored |
| Debug overlay at start | `DebugOverlay` | none | System and updates | Developer | Toggle | always | `debug_overlay` |

Quality and Render scale stay two rows in one section. One merged control would lose the pairs the old build could store (High at 50 percent), and the keys `quality` and `render_scale` stay as they are.

## Deep links

A path is `category/row` in lower case with hyphens, from the new titles: `picture/quality`, `sound/audio-output`, `system-and-updates/logs`. Row slugs are unique, so a path written for the old categories (`video/reduced-motion`, `playback/deinterlace`) still opens its row.

## Layout

Two structures were drawn. Both use the menu bar above, the help strip below and the Back pill in pointer mode.

A, two panes (the old shape, regrouped). The category column stays on the left and the page on the right.

```
1280x720                                              390x844
+----------------------------------------------------+ +----------------+
| Settings                                           | | Settings       |
| > Picture       | Rendering                        | | Sources   >    |
|   Auto, HDR on  |  Quality   [Auto|High|Med|Low]   | | Picture   >    |
| Sound           |  Render scale [Auto|100|75|50]   | | Sound     >    |
|   HDMI 1, 5.1   | Video                            | | ...            |
| Subtitles       |  Deinterlacing [Off|Auto|Always] | +----------------+
| ...             |  HDR output    [Auto|Off]        | | < Picture      |
|                 | Screen                           | | Rendering      |
|                 |  Safe area  ---o---  2 percent   | | Quality        |
+----------------------------------------------------+ | [Auto|High|..] |
                                                       +----------------+
```

B, one column that drills in. The category list fills the column, Select opens the page in the same place, Back returns to the list with the category still focused.

```
1280x720                                              390x844
+----------------------------------------------------+ +----------------+
| Settings                                           | | Settings       |
|  [i] Sources              3 sources, 1 tuner   >   | | [i] Sources  > |
|  [i] Picture              Quality auto, HDR on >   | |  3 sources     |
|  [i] Sound                HDMI 1, 5.1          >   | | [i] Picture  > |
|  [i] Subtitles            44 px, plate on      >   | |  Quality auto  |
|  [i] Accessibility        Key hints on         >   | | [i] Sound    > |
|  [i] Remote and network   Connected            >   | |  HDMI 1, 5.1   |
|  [i] System and updates   Up to date, up 3 h   >   | | ...            |
+----------------------------------------------------+ +----------------+
+----------------------------------------------------+ +----------------+
| < Settings / Picture                               | | < Picture      |
|  Rendering                                         | | Rendering      |
|  Quality             [Auto | High | Medium | Low]  | | Quality        |
|  Render scale        [Auto | 100 | 75 | 50]        | | [Auto|High|Med]|
|  Video                                             | | [Low]          |
|  Deinterlacing       [Off | Auto | Always]         | | Render scale   |
|  HDR output          [Auto | Off]                  | | [Auto|100|75]  |
|  Display link        3840x2160 60 Hz, HDR10        | | [50]           |
|  Screen                                            | | Video          |
|  Safe area margin    ----o------  2 percent        | | Deinterlacing  |
+----------------------------------------------------+ +----------------+
```

Chosen: B. It is the structure of the glass_bench `SettingsScreen` (a category page, then a row page, the same at every width), so the widget layer draws it with no tvbench layout of its own. Every width has one focus region and one Back rule: Back goes up one level, from a page to the list and from the list to the menu. Seven categories fit at 720p without scrolling, and the summary on each line says what A showed by keeping the page open. A needs a second focus region, a Left and Right hop between panes and a different shape at phone width, which is the code that made the old screen hard to change.
