# Settings structure

How the Settings rows are grouped, what each row looks like and why. The registry in `crates/tv-app/src/settings_registry.rs` is the one source: this page and the registry list the same categories, and a test checks that.

## Categories

Grouped by what a person is looking for, not by the module that owns the code. Seven categories, six on a build without the `os` feature.

| Category | Sections | What a person comes here for |
|---|---|---|
| Sources | Your sources, Live TV, Programme guide, Posters and details | add or fix a server, folder or tuner, the channel screens, the guide, metadata services |
| Picture | Rendering, Video, Screen | how the picture looks and fits the TV |
| Sound | Output, Level, Receiver | where the sound goes and how loud |
| Subtitles | Text, Placement and timing | how subtitles look and when they show |
| Accessibility | one section, no heading | motion, contrast and the key hints at the bottom |
| Remote and network | Remote, TV control, Network | phone remote, HDMI CEC, Wi-Fi and address (`os` feature only) |
| System and updates | Updates, About, Diagnostics | app and system updates, version, benchmark, logs, cache |

Rules the registry tests hold:

- Every row sits in exactly one category and one section.
- A category has at least three rows on the box (the `os` build with a remote and a tuner) unless it is a hub. Sources is the one hub: its first section is the source cards.
- Row labels are unique across the whole registry, so search and deep links never land on two rows.
- A category with one section shows no section heading. A section with no visible row is not drawn, nor is its heading.
- A category with no visible row is not listed (Remote and network on a build without `os`).

Why seven and not eleven:

- Playback (two deinterlacing rows) was the same question as Picture: how the video is prepared before it is shown.
- Metadata and Live TV were links and guide options for sources. They are sections of Sources, next to the sources they act on.
- Network alone was one link. Phone remote, CEC and Network are the ways the box talks to other devices.
- Updates without the `os` feature was one row. Updates, version and diagnostics answer the same question: what is this box running and is it healthy.
- Reduced motion, High contrast and Key hints are how the interface is read, not how the film looks.

Without the `os` feature Remote and network is not listed and Phone remote sits in Accessibility, in a Remote section. A row has one home per build; the `cfg` on the row decides it.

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

| Row | Pref | Old | New | Section | Kind | Shown when |
|---|---|---|---|---|---|---|
| Channels | `LiveTv` | Live TV | Sources | Live TV | Open | tuner |
| Tuner status | `TunerStatus` | Live TV | Sources | Live TV | Open | tuner |
| Scan for channels | `TunerScan` | Live TV | Sources | Live TV | Open | tuner |
| Guide in the background | `GuideBackground` | Live TV | Sources | Programme guide | Toggle | tuner |
| Guide quiet hours | `GuideQuiet` | Live TV | Sources | Programme guide | Choice: Off, 18 to 23, 22 to 07 | tuner |
| Guide only when idle | `GuideIdle` | Live TV | Sources | Programme guide | Toggle | tuner |
| Metadata services | `Metadata` | Metadata | Sources | Posters and details | Open | always |
| Quality | `Quality` | Video | Picture | Rendering | Choice: Auto, High, Medium, Low | always |
| Render scale | `RenderScale` | Video | Picture | Rendering | Choice: Auto, 100, 75, 50 percent | always |
| Deinterlacing | `Deinterlace` | Playback | Picture | Video | Choice: Off, Auto, Always | always |
| Deinterlacing quality | `DeinterlaceQuality` | Playback | Picture | Video | Choice: Automatic, Motion adaptive, Bob | always |
| HDR output | `HdrOutput` | Video | Picture | Video | Choice: Auto, Off | always |
| Display link | `Display` | Video | Picture | Video | Info | `os`, link |
| Safe area margin | `Overscan` | Video | Picture | Screen | Number: 0 to 5 percent | always |
| Screensaver | `Screensaver` | Video | Picture | Screen | Choice: Never, 1, 5, 15, 30 min | always |
| Audio output | `Audio(Output)` | Audio | Sound | Output | Picker | always |
| Speakers | `Audio(Channels)` | Audio | Sound | Output | Choice: Auto, 2.0, 5.1, 7.1 | always |
| Test sound | `Audio(TestSound)` | Audio | Sound | Output | Action: Play | always |
| Volume | `Audio(Volume)` | Audio | Sound | Level | Number: 0 to 100, step 5 | always |
| Mute | `Audio(Mute)` | Audio | Sound | Level | Toggle | always |
| Audio delay | `Audio(Delay)` | Audio | Sound | Level | Number: minus 500 to 500 ms, step 50 | always |
| Receiver | `Audio(Receiver)` | Audio | Sound | Receiver | Info | always |
| Passthrough | `Audio(Passthrough)` | Audio | Sound | Receiver | Info | always |
| Subtitle size | `Subtitle(Size)` | Subtitles | Subtitles | Text | Choice: 32, 38, 44, 52, 62 px | always |
| Subtitle plate | `Subtitle(Plate)` | Subtitles | Subtitles | Text | Toggle | always |
| Plate opacity | `Subtitle(Opacity)` | Subtitles | Subtitles | Text | Choice: 0, 25, 50, 75, 100 percent | always |
| Subtitle position | `Subtitle(Position)` | Subtitles | Subtitles | Placement and timing | Choice: Bottom, Slightly raised, Raised, High | always |
| Subtitle delay | `Subtitle(Delay)` | Subtitles | Subtitles | Placement and timing | Number: minus 10 to 10 s, step 0.1 | always |
| Reduced motion | `ReducedMotion` | Video | Accessibility | none | Toggle | always |
| High contrast | `HighContrast` | Video | Accessibility | none | Toggle | always |
| Key hints | `KeyHints` | Remote | Accessibility | none | Toggle | always |
| Phone remote | `Remote` | Remote | Remote and network (Accessibility without `os`) | Remote | Action: Forget phones | remote |
| HDMI control (CEC) | `CecWake` | Remote | Remote and network | TV control | Action: Wake the TV | `os` |
| HDMI input | `CecActive` | Remote | Remote and network | TV control | Action: Switch the TV here | `os` |
| Wi-Fi and address | `Network` | Network | Remote and network | Network | Open | `os` |
| App update | `Updates` | Updates | System and updates | Updates | Action: Check now | always |
| Check for updates | `OsCheck` | Updates | System and updates | Updates | Action | `os`, updates |
| Install updates | `OsInstall` | Updates | System and updates | Updates | Action | `os`, updates |
| Restart to finish | `OsRestart` | Updates | System and updates | Updates | Action | `os`, updates, reboot |
| Install security updates automatically | `OsSecurity` | Updates | System and updates | Updates | Toggle | `os`, updates |
| Last update result | `OsResult` | Updates | System and updates | Updates | Info | `os`, updates |
| About this box | `System` | System | System and updates | About | Info | always |
| Benchmark | `Benchmark` | System | System and updates | About | Info | always |
| Logs | `Logs` | System | System and updates | Diagnostics | Open | always |
| Clear cache | `ClearCache` | System | System and updates | Diagnostics | Action: Clear | always |

Quality and Render scale stay two rows in one section. One merged control would lose the pairs the old build could store (High at 50 percent), and the keys `quality` and `render_scale` stay as they are.

## Deep links

A path is `category/row` in lower case with hyphens, from the new titles: `picture/hdr-output`, `sound/audio-output`, `system-and-updates/logs`. Row slugs are unique, so a path written for the old categories (`video/hdr-output`, `playback/deinterlace`) still opens its row.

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
