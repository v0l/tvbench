# Providers

A provider is a source of media: a Jellyfin server, a folder, a DLNA box. The launcher knows only the traits in `tv-core::provider`. A new provider is a module or crate that implements them and registers a factory. Nothing in `glass_bench_render`, the focus engine or the screens changes.

Providers are for services you own and for free or licensed content. No torrent, debrid or pirated sources, ever. A change that adds one is closed.

## Traits

`Provider` is the identity: `id`, `display_name`, `icon`, `capabilities`, `auth_state`, `health`. It hands out optional capability objects:

| Capability | Trait | Gives |
|---|---|---|
| Browse | `Browse` | sections, home rows, paged items |
| Search | `Search` | paged results, ranked by `tv_core::text_match`. A provider may return a superset of the true matches and the registry ranks the merged list with the same scores (simpler than carrying a score through every provider, and it keeps server side search for Jellyfin and Emby unchanged). `names` lists titles for the "Did you mean" suggestion. DLNA sends one `dc:title contains` term per word (original and folded) joined with `or`, then the provider ranks what the server returns |
| Details | `DetailsCap` | an item with children (seasons, episodes, tracks) and similar items |
| Playable | `Playable` | streams with audio, subtitle tracks, chapters and a resume position |
| Progress | `Progress` | report position, set watched, set favourite |
| Live | `Live` | channels and a programme guide |

A missing capability returns `None` and the UI hides the matching action.

`MediaKind` is Movie, Show, Season, Episode, Anime, Music, Album, Track, Photo, Channel, Collection or `Other(String)`. Ids are `provider:id`, so two instances of one type never clash. Artwork is a set of typed images (poster, backdrop, logo, thumb) with a url, a blurhash and a seed, and an image with no url gets a generated placeholder. The UI renders by kind and capability and never branches on a provider name.

Every call is async and takes a `Ctx` with a request id, a timeout and a `CancelToken`. Long lists page with an opaque cursor. Errors are typed: `Unauthorised`, `Offline`, `NotFound`, `RateLimited`, `Unsupported`, `Cancelled`, `Timeout`, `Other`, and every screen has a state for each.

## Registry and the provider list

The provider list lives in `config.db` ([storage.md](storage.md)). `providers.toml` is the import and export format: `tvbench config export` writes it, `tvbench config import` reads it ([cli.md](cli.md)), and a `providers.toml` found in the config directory on first start is imported once and renamed to `providers.toml.imported`. The format is:

```toml
[[provider]]
id = "living-room"
type = "jellyfin"
name = "Living room"
url = "http://192.168.1.10:8096"
credentials = "living-room"

[[provider]]
id = "films"
type = "local_folder"
path = "/media/films"
```

Several instances of one type can run. `credentials` is a reference into the credential store, never a secret: the parser refuses a `password`, `token`, `api_key`, `secret` or `access_token` key. On the box the store is a 0600 file, on a desktop the OS keychain.

Home merges rows from every enabled provider. Continue watching and Next up are one row across providers, and each card carries a source badge. The settings screen adds, edits, tests, disables, reorders and removes providers.

## Config spec: required for every provider type

Every type is registered with `Registry::register_type(spec, factory)`. The `ConfigSpec` (in `tv_core::sources`) is not optional: a type cannot be registered without one, and `crates/tv-providers/tests/config_specs.rs` fails when a spec has a field with no label or help, a secret field stored in `providers.toml`, a credential field that is not a secret, or a listed type with no connector. `Registry::config_spec(type)` returns it.

A spec holds: `kind`, `title`, `description` (one line shown in the Add list), `icon` key, `sign_in` styles (`None`, `UserPassword`, `QuickConnect`, `Token`), an optional `discovery` flag (the kind answers `Connector::sweep` and `Connector::probe`, which return `Found` entries with the values to fill in), `listed` (false for built in test libraries), `libraries` (show library visibility rows), `require_any` groups, `actions` (each may name the values it needs with `Action::when` and `needs`, and `opens_scan` saves and opens the scan screen), and ordered `fields` (each may be shown only for some values with `Field::when`). Which rows each kind shows is in [source-editor.md](source-editor.md).

A field has `key`, `label`, `kind` (`Text`, `Url`, `Path`, `Folder`, `Secret`, `Choice`, `Toggle`, `Number`), `store` (`Id`, `Name`, `Enabled`, `Url`, `Path` go to the toml entry, `Option` goes to `[provider.options]`, `Credential` goes to the credential store, `Transient` is never saved), `default`, `help`, `required`, `choices`, a number range, `must_exist`, `executable`, a default `port` and `internal` for values the UI sets itself.

The Add flow is `tv_core::sources::Editor`, a state machine with no GPU: pick a source (found servers and one card per type), fill the form, test, save. `Editor::add` and `Editor::edit` drive it and `Book` (add, edit, remove, enable, move up, sign out) writes the provider list and secrets to `config.db` in transactions. A `providers.toml` that does not parse is copied to `providers.toml.bak`, left in place, and shown in a toast. The Settings Sources screen and first boot setup both host this one flow (`view_sources.rs`, `view_setup.rs`). `Editor::detect` returns one effect per listed kind that declares discovery, and each answer is added to the Pick grid without moving the focus. Emby and Jellyfin ask on UDP 7359 (broadcast to each subnet) and on mDNS (`_jellyfin._tcp`, `_emby._tcp`). DLNA sends an SSDP M-SEARCH (MX 2, three sends 300 ms apart, MediaServer and ContentDirectory targets) from every non loopback IPv4 address and also listens for `ssdp:alive` NOTIFY. Every SSDP answer is vetted in parallel (3 s each): the description is fetched, a SAT>IP device goes to the Tuner card, a device without its own ContentDirectory is rejected, and a media server must answer a root `Browse` of one item. The pick screen says `Searching... found N of <types>` and afterwards one line per type with answered, offered and rejected counts and each rejection reason. The `Add by address` card on the Pick screen asks every kind with discovery to probe the host (ports 8096, 8920, 32469, 8200, 9000, 32400, 8080, 9090 and unicast SSDP on 1900); what answered joins the Pick screen as found devices, and when nothing answers the Pick screen says why. Failures read as plain words (`dlna::explain`): no media library, the server refused to list its content (with the UPnP error and meaning), cannot reach the device, the device did not answer the browse request. Kinds without discovery just show as cards.

Spec fields per shipped type:

| type | fields |
|---|---|
| `jellyfin` | id, name, enabled, server address, username, password (never saved), saved sign in (credential), default quality cap, preferred audio and subtitle language, direct play. Quick Connect, password sign in, network discovery, library visibility |
| `emby` | same as Jellyfin without Quick Connect and discovery |
| `local_folder` | id, name, enabled, folder (picked from the app's own list), include sub folders, sidecar kind, Scan now |
| `radio` | id, name, enabled, station list file, radio-browser server, country and language filters, add one station by name and stream address |
| `dlna` | id, name, enabled, device description address, start container, find devices with SSDP |
| `remote` | id, name, enabled, program path, arguments |

A source with no metadata of its own can be filled in from TMDB or TheTVDB, per source and off by default. See [metadata.md](metadata.md).

### Adding a provider

1. Write the module and its factory as before.
2. Write a `ConfigSpec` next to it and pass it to `register_type`.
3. Register a `Connector` (`Registry::set_connector`) for Test connection. `specs::Generic` builds one from the factory for simple types.
4. Run `cargo test -p tv-providers --test config_specs`.

## Shipped providers

Each is a cargo feature of `tv-providers`.

| type | feature | config | notes |
|---|---|---|---|
| `jellyfin` | `jellyfin` | `url`, `credentials` | credentials entry is `user_id:token` |
| `emby` | `emby` | `url`, `credentials` | the Jellyfin client with `/emby` paths and the `X-Emby-Authorization` header |
| `local_folder` | `local-folder` | `path` | sidecar json or nfo |
| `radio` | `radio` | `path` to a station list or `url` of a radio-browser server | free to air only |
| `dlna` | `dlna` | `url` of the device description, or none to find one with SSDP | ContentDirectory Browse and Search |
| `remote` | `remote` | `path` to a program | out of process |
| `iptv` | `iptv` | `url` of an M3U playlist, `path` of an XMLTV guide | playlist capped at 8 MiB and guide at 128 MiB, 60 second deadline. The caps come from a generated 5,000 channel guide of three days at 24 programmes a day with descriptions (105 MB) and a 5,000 channel playlist (0.86 MB). A playlist or guide address with a user name, password or token is kept in the credential store as `<id>.url` and `<id>.path`, and `providers.toml` holds only the host. Errors, the info panel and logs show the host only. For a SAT>IP box use the `tuner` type, which scans and reads the guide itself |
| `tuner` | `tuner` | `url` of a SAT>IP server or HDHomeRun, options `backend` (`satip`, `hdhomerun`, `dvb`), `plan`, `source`, `adapter`, `path` of an optional XMLTV override | see Tuner below |

## Tuner

The `iptv` type is only an M3U playlist and an XMLTV file, and the UI calls it IPTV playlist. The `tuner` type (feature `tuner`, module `tv-providers::tuner`) tunes inside the app. It sits behind the `TunerBackend` trait (`describe`, `open`, `stream_url`, optional `lineup` and `rescan`), so the provider, the scan and the guide never know which hardware is below.

| backend | discovery | tuning | channels |
|---|---|---|---|
| `satip` | SSDP M-SEARCH for `urn:ses-com:device:SatIPServer:1`, device description gives the frontend count per DVB-S, S2, T, T2, C | RTSP SETUP and PLAY with the SAT>IP query (`src`, `freq`, `pol`, `msys`, `mtype`, `sr`, `fec`, `bw`, `pids`), RTP over UDP, keep alive, TEARDOWN, signal from the RTCP tuner string. A full server answers 503 and shows as no free tuner | from the app's own scan |
| `hdhomerun` | UDP 65001 discover packet with CRC, then `discover.json` | the device's own `/auto/v<channel>` URLs | `lineup.json`, no app scan. `device_rescan` posts `lineup.post?scan=start` and reads `lineup_status.json` |
| `dvb` | `/dev/dvb/adapterN`, hidden when `/dev/dvb` is absent | DVB v5 `FE_SET_PROPERTY`, LNB voltage and tone, demux PES filters to the dvr node, served to the player on a loopback HTTP address | from the app's own scan |

Scan: Scan for channels (the tuner form, which saves the source first, or Settings, Live TV) opens the scan screen, which runs `connector::start_scan` on the transponder list of the chosen `plan` through a pure state machine (`tuner::scan::Scan`). Per transponder it tunes once and reads PAT, SDT and NIT (every section of each, since the SDT and NIT come in several), then adds the PMT pids to the same stream (SAT>IP `PLAY` with `addpids` over RTSP, a second short request over the minisatip HTTP form). It stops reading as soon as PAT and SDT are complete and the NIT is complete or already read from another transponder of the same network. It gives up on a transponder when the stream's own signal reading says no lock after `lock_wait` (2.5 s: the slowest of 10 locks measured on a minisatip box was 1.5 s from tune to a locked reading, plus 1 s margin), so an empty transponder costs about 2.7 s instead of 16 s and a busy one 1 to 3 s after the first. The reading is polled every 250 ms and the minisatip state page is read at most every 500 ms. Transponders the NIT announces are scanned first, and transponders that gave no signal in the last scan are tried last. A scan that did not tune the whole plan is never marked complete and says `N of M transponders tuned`. Services are keyed by original network, transport stream and service id, so one service heard on two transponders is listed once. A logical channel number from the NIT is used when present, other services fill the free numbers. Data services are dropped. A service with the scrambled flag in the SDT or a CA descriptor in the PMT is kept in the list, marked encrypted with the reason, and refused for playback. Progress is written to `tuner-<id>.json` in the config folder after every transponder, so Cancel keeps the channels found and the next scan carries on from the queue. A fresh scan (`fresh` in `start_scan`) starts again. The scan timings are tested with a fake backend on a virtual clock (`tests/scan_timing.rs`) using the repetition rates of ETSI TR 101 211 (PAT and PMT 100 ms, SDT 2 s, NIT 10 s).

Stream metadata: the scan also reads the BAT (table 0x4A, PID 17). A bouquet name from it is stored on each service it lists, a logical channel number from the BAT (descriptor 0x83, or the Sky 0xB1 numbers) or from the NIT is stored as `lcn`, the SDT provider name as `provider`, and the HD flag from the service type as `hd`. The Live TV list sorts by `lcn` first and keeps scan order for services without one. The group chips are All, Favourites, TV, Radio, HD, Free to air, Encrypted, then Entertainment, Movies, Sport, News, Kids and Music when a bouquet name or the guide genres of some channel give that genre. The guide stores the extended text, genre, rating, series and episode CRIDs (descriptor 0x76) per event. Logos and programme text are described in [metadata.md](metadata.md).

Plans: satellite tables are converted from the dtv-scan-tables project (linuxtv.org, GPL 2 and LGPL 2.1 data files) into `tuner/plans/*.txt` for Astra 19.2E, Astra 28.2E and Hotbird 13E. Terrestrial UHF 8 MHz channels 21 to 69 and European cable 114 to 858 MHz at 6900 ksym/s are generated. The NIT widens each of them.

Guide: the Live screen refresh (`Tuner::refresh_guide`) and the background guide in Settings, Live TV (`Tuner::background_guide_step`) listen to EIT (PID 18) and TDT on each stored transponder, parses present and following and schedule tables (EN 300 468), picks the short event text in the preferred language and falls back to the first one, and merges into `tuner-<id>-guide.json`. Times are UTC from MJD and BCD. The TOT local offset is read for display. `live.guide` answers from that file. An XMLTV `path` overrides it for a channel when it has the service id, key or name. The Python helper that did this outside the app is removed.

Signal readings: every backend maps to one `Reading` (locked, strength percent, quality percent). SAT>IP reads the `ver=1.0;src=1;tuner=fe,level,lock,quality,...` string (level 0 to 255, quality 0 to 15, with minisatip's workarounds for servers that report level 0 or quality 0), from the RTCP packet over RTSP and from minisatip's `/state.json` over its HTTP form. `Tuner status` lists each frontend from `/state.json` (name, type, in use by another client, frequency, lock, level, quality) and HDHomeRun's `/status.json` is mapped to the same type.

The address field accepts `http://host:8875` for minisatip's HTTP streaming form (`GET /?src=1&freq=...&pids=...` answered `200 video/mp2t`), `rtsp://host:554` or a bare host for RTSP. Fixtures `tests/fixtures/satip/minisatip_desc.xml` and `minisatip_state.json` are real replies from a minisatip v2.0.226 box. Not yet done: unicable LNBs, blind scan, other vendors' description XML fixtures.

HDHomeRun field names come from SiliconDust's HTTP API page (https://info.hdhomerun.com/info/http_api, the `discover.json` sample is used as a test fixture) and from Jellyfin's HDHomeRun client (https://github.com/jellyfin/jellyfin, `src/Jellyfin.LiveTv/TunerHosts/HdHomerun`: `GuideNumber`, `GuideName`, `VideoCodec`, `AudioCodec`, `URL`, `Favorite`, `DRM`, `HD` in `lineup.json`, and `ModelNumber`, `LineupURL`, `BaseURL`, `DeviceID`, `FriendlyName`, `TunerCount` in `discover.json`). No public source gave a `status.json` or `lineup_status.json` sample, so those two parsers are not checked against a device: they follow the documented names, are checked only against handmade samples (the tests say so in their names), ignore unknown fields and give no reading when a signal field is missing.

Signal and frontend rows: `Provider::signal` and `Provider::frontends` carry the readings to the app. Live TV is the top level Live screen (see [live-tv.md](live-tv.md)), the Settings row opens it. The Tuner row lists each frontend, its type, lock, level, quality and whether another client uses it. While watching, Page Up and Page Down change channel and skip encrypted ones, and the playback info panel shows the signal and the zap time, the time from the key press to the first frame. The Zap time row and one "Zap: stage" row per stage and the `zap stages:` log line split that time (`zap_stages::ZapStages`, the only zap timer): stream lookup, tuner lock and first bytes, PAT wait, PMT wait, first key frame (all read from the stream by `stream_tap`), decoder open and first picture. A live tuner url is opened with a probe of one key frame interval plus one PMT repeat (0.96 s and 0.5 s, 1.46 s, derived from a sweep on a real SAT>IP box where every channel found all its streams from 1 s) instead of the demuxer default of 5 s, which delayed the first picture by 3 to 5 s.

Scan screen: Settings, Scan for channels opens a progress screen. A top block names what is tuned now (frequency, polarisation, symbol rate, system and modulation) with a live signal meter, quality, and a lock chip (locked, searching, no signal), refreshed about once a second from the stream's own reading (RTCP for RTSP, the state page for the HTTP form) off the render thread. Below it, the finished transponders on the left (pol, rate, system, lock, quality meter, seconds taken) and the services found so far on the right, newest first, with number, name, TV or Radio tag, HD tag and a lock icon for encrypted ones. A footer gives transponders done of total, TV, radio and encrypted counts, elapsed time and a time left that is the measured mean per finished transponder times the transponders left, shown after 3 transponders. Left and Right move between the lists, Select on a service shows its frequency, service id and pids. The model is `tuner::progress::Board`, fed by `scan::collect_watched`. Both columns stack at phone width. Back while scanning stops the scan and keeps what was found; opening the screen again carries on from the queue, and its subtitle says how far the last scan got. When every frontend is in use, playing a channel fails with a plain message saying to stop the other stream or wait.

LNB: `lnb` is `universal` or `single` and a single band LNB scans only the low band. `source` is the DiSEqC input 1 to 4 and goes out as `src`. Unicable and blind scan are not built.

The SAT>IP, HDHomeRun and DVB paths run only against fakes, apart from a real minisatip run (tune, scan with cancel and resume, signal, guide) described in [status.md](status.md). A minisatip with one cable on the second input must be started with `-e 1` so requests reach the wired frontend, and the playlist URLs need the right polarity and no `fec`.

## Write one

1. Implement `Provider` and the capabilities you have in a module of `tv-providers` behind a feature.
2. Register a factory in `register_all` with a `ConfigSpec`. A type without a spec does not register.
3. Run `tv-core::provider_tests::run_all` against it with a `Fixture` and a fake server written in the test, with no network. The suite checks identity and capability agreement, paging against one big page, search hit and miss, details of each kind, stream resolution, a progress write and read back, error mapping and cancellation.

Jellyfin answers an unknown id with its root folder, so the provider maps that to not found. Jellyfin 12 rejects the old `X-Emby-Authorization` header and wants `Authorization: MediaBrowser ...`. Progress goes through the user data endpoint so a stopped position lands in Continue watching.

## Out of process providers

Compiled in providers are typed and fast. A provider in another language or process uses `RemoteProvider` (`crates/tv-providers/src/remote.rs`), which turns each trait method into a request. A crash cannot take the launcher down. Enable it with `type = "remote"` and `path` set to the program. `tvbench-demo-provider` in the same crate is a working example that serves the Demo library, and the conformance suite runs against it.

### Transport

Newline delimited JSON over a Unix domain socket. The launcher starts the process, passes the socket path in `TVBENCH_PROVIDER_SOCKET` and the configured values as JSON in `TVBENCH_PROVIDER_CONFIG`. It opens one connection per request and a short second one for `cancel`, so a provider must answer concurrently and keep accepting connections. Credentials come through the `credential` request, never the environment.

### Envelope

```json
{ "v": 1, "id": 17, "method": "browse.row_items", "params": { "row": "latest", "page": { "cursor": null, "limit": 20 } } }
{ "v": 1, "id": 17, "result": { "items": [], "total": 0, "next": null } }
{ "v": 1, "id": 17, "error": { "error": "not_found" } }
```

Cancel a request with `{ "v": 1, "method": "cancel", "params": { "id": 17 } }` and the provider answers the original with `cancelled`. Params may carry `timeout_ms`.

The first request is `hello` with `{ "versions": [1] }`. The provider answers `{ "version": 1, "id": "...", "display_name": "...", "icon": "...", "capabilities": ["browse", "search"] }`, or `unsupported` and the launcher shows it as incompatible.

### Methods

| Method | Params | Result |
|---|---|---|
| `health` | none | `"ok"`, `"degraded"` or `"down"` |
| `auth_state` | none | `"signed_in"`, `"signed_out"`, `"not_required"` or `"expired"` |
| `browse.sections` | none | list of `{ id, title, kind }` |
| `browse.section_items` | `section`, `page` | `Page<MediaItem>` |
| `browse.home_rows` | none | list of `{ id, title, role, kind }` |
| `browse.row_items` | `row`, `page` | `Page<MediaItem>` |
| `search.search` | `query`, `page` | `Page<MediaItem>` |
| `details.details` | `id` | `{ item, children, similar }` |
| `playable.streams` | `id` | list of `Stream` |
| `progress.report` | `id`, `position_secs`, `finished` | `null` |
| `progress.set_watched` | `id`, `watched` | `null` |
| `progress.set_favourite` | `id`, `favourite` | `null` |
| `live.channels` | none | list of `{ item, number, tuned_to, radio }` |
| `live.guide` | `channel` | list of `{ channel, title, start_secs, end_secs, description, genre, rating }` |

The `Live` trait also has `guides` (a batch, defaults to one `guide` call each), `refresh_guide` (read the guide from the air for the given channels, default unsupported) and `set_channel_favourite` (default unsupported). The tuner answers `guides` from its EIT cache in one read, tunes once per transponder in `refresh_guide`, and keeps favourites in `tuner-<id>.json`.

A method for an undeclared capability is answered with `unsupported`.

### Types and errors

JSON shapes are the serde output of the Rust types in `tv-core::media` and `tv-core::provider`, which are the schema of record. Enum values are snake case. `MediaKind` is a string, or `{ "other": "podcast" }`. A `MediaItem` carries `id` as `{ "provider": "...", "id": "..." }`, or a bare string that the launcher namespaces. Unknown fields are ignored.

Errors: `{ "error": "unauthorised" | "offline" | "not_found" | "unsupported" | "cancelled" | "timeout" }`, `{ "error": "rate_limited", "retry_after_secs": 30 }` or `{ "error": "other", "message": "..." }`.

The version is one integer. Adding an optional field or a method is not a version change. Removing or changing meaning is. The launcher supports the current version and the one before.
