# Source editor

How a source is added or changed: the Add flow from Settings and from first boot setup, and the Edit flow from a Settings source card. The state machine is `tv_core::sources::Editor`; the screen is `crates/tv-app/src/view_sources/`. First boot setup shows the same editor and the same screen.

## The flow

1. Pick. The screen opens and one search for every kind that can be found on the network starts at once. Found devices are listed first as cards with a Connect pill. Below them are the kinds of source, and the first card of that group is Add by address.
2. Form. Picking a kind opens its form. Picking a found device fills the address and goes straight to sign in or to the connection check, and lands on the form only when that fails. Add by address asks for a host, tries the usual ports of every kind that can be found, and puts what answered at the front of the Pick screen as found devices.
3. Done. Add source saves and goes back to Settings (or to the next setup step). Scan for channels on a tuner saves first and then opens the scan screen.

## Rules

- The network search runs once per Pick screen and is offered nowhere else. A form never has a Find row.
- Add by address is a card on the Pick screen, a way to enter a source like a typed host. A form never has an Add by address row: the address field of the form is where an address is typed.
- A form shows only the fields that apply to the values it holds. A field or action can name the values it needs (`Field::when`, `ConfigSpec::action_when`), and is hidden otherwise.
- Sign in rows show while signed out. Once signed in they make way for Account, Sign out and the library toggles.
- Order: fields, sign in, libraries, actions, Reset to defaults, Test connection, Add source (Save changes when editing), Cancel.
- The channel scan has one flow. Scan for channels in the tuner form and in Settings, Live TV, both open the scan screen (`view_scan::ScanScreen`) through `App::open_scan_for_entry`, with the job built by `app::scan_job_for`. Stop and resume are on that screen.
- Reading the guide from the air belongs to the Live screen (refresh) and to Settings, Live TV (background guide), not to the form.

## Tuner fields

| Field | SAT>IP | HDHomeRun | DVB card |
|---|---|---|---|
| Tuner type | yes | yes | yes |
| Tuner address | yes | yes | no, the card is in the box |
| Network to scan | yes | no, the device keeps its own lineup | yes |
| LNB type | satellite plan only | no | satellite plan only |
| DiSEqC input | satellite plan only | no | no |
| DVB adapter | no | no | yes |
| Guide override | yes | yes | yes |
| Scan for channels | yes | no | yes |
| Rescan on the device | no | yes | no |

## Decision table

Rows of the Add form per kind and state. Every form also ends with Reset to defaults, Test connection, Add source and Cancel, and every kind carries Display name, Id and Enabled. Picked means a found device was chosen on the Pick screen; typed means an address was typed into the form or through the Add by address card. Neither adds a row.

| Kind | Nothing entered | Address typed or device picked | Signed in |
|---|---|---|---|
| Jellyfin | Server address, quality and language options, Sign in with Quick Connect, Sign in with a password | same | Server address, options, Account, Sign out, one Show row per library |
| Emby | Server address, options, Sign in with a password | same | Server address, options, Account, Sign out, library rows |
| DLNA server | Device description address, Start container | same | no sign in |
| Folder | Folder, Include sub folders, Sidecar files, Scan now | same | no sign in |
| Radio | Station list file, Radio-browser server, filters, new station name and address, Add the station to the list | same | no sign in |
| IPTV playlist | Playlist, Guide | same | no sign in |
| Tuner, SAT>IP | Tuner type, Tuner address, Network to scan, Guide override, Scan for channels | adds LNB type and DiSEqC input once a satellite plan is chosen | no sign in |
| Tuner, HDHomeRun | Tuner type, Tuner address, Guide override, Rescan on the device | same | no sign in |
| Tuner, DVB card | Tuner type, Network to scan, DVB adapter, Guide override, Scan for channels | adds LNB type once a satellite plan is chosen | no sign in |
| Provider program | Program, Arguments, Restart the program | same | no sign in |

The registry test `every_kind_shows_the_rows_of_the_decision_table` in `crates/tv-providers/tests/config_specs.rs` holds this table as data, and `no_form_offers_a_search_or_an_address_row` checks that no state of any kind shows a Find or Add by address row.

## Layout

Two layouts were drawn with `layoutshots` at 1280x720 and 390x844:

- A: the Pick screen keeps the card grid, found devices first, and Add by address is the first card of the kinds. The form is one list with the actions after the fields.
- B: Add by address is a wide bar across the top of the Pick screen above the found devices, and the form keeps Test connection and Add source in a footer that does not scroll.

A is built. Add by address is a way to add one source, so it sits with the other ways and is reached with the same moves. B's bar pushed the kinds a full row down at 1280x720 and the layout check found text crossing the bar there; B's fixed footer took 190 px at 1280x720 and left four of fifteen form rows visible, where A shows six.
