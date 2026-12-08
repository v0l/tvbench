# Providers

A provider is a source of media: a Jellyfin server, a folder, a DLNA box. The launcher knows only the traits in `tv-core::provider`. A new provider is a module or crate that implements them and registers a factory. Nothing in `glass_bench_render`, the focus engine or the screens changes.

Providers are for services you own and for free or licensed content. No torrent, debrid or pirated sources, ever. A change that adds one is closed.

## Traits

`Provider` is the identity: `id`, `display_name`, `icon`, `capabilities`, `auth_state`, `health`. It hands out optional capability objects:

| Capability | Trait | Gives |
|---|---|---|
| Browse | `Browse` | sections, home rows, paged items |
| Search | `Search` | paged results |
| Details | `DetailsCap` | an item with children (seasons, episodes, tracks) and similar items |
| Playable | `Playable` | streams with audio, subtitle tracks, chapters and a resume position |
| Progress | `Progress` | report position, set watched, set favourite |
| Live | `Live` | channels and a programme guide |

A missing capability returns `None` and the UI hides the matching action.

`MediaKind` is Movie, Show, Season, Episode, Anime, Music, Album, Track, Photo, Channel, Collection or `Other(String)`. Ids are `provider:id`, so two instances of one type never clash. Artwork is a set of typed images (poster, backdrop, logo, thumb) with a url, a blurhash and a seed, and an image with no url gets a generated placeholder. The UI renders by kind and capability and never branches on a provider name.

Every call is async and takes a `Ctx` with a request id, a timeout and a `CancelToken`. Long lists page with an opaque cursor. Errors are typed: `Unauthorised`, `Offline`, `NotFound`, `RateLimited`, `Unsupported`, `Cancelled`, `Timeout`, `Other`, and every screen has a state for each.

## Registry and providers.toml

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

A spec holds: `kind`, `title`, `description` (one line shown in the Add list), `icon` key, `sign_in` styles (`None`, `UserPassword`, `QuickConnect`, `Token`), an optional `discovery` (label and kind label, filled by `Connector::discover`, which returns `Found` entries with the values to fill in), `listed` (false for built in test libraries), `libraries` (show library visibility rows), `require_any` groups, `actions`, and ordered `fields`.

A field has `key`, `label`, `kind` (`Text`, `Url`, `Path`, `Folder`, `Secret`, `Choice`, `Toggle`, `Number`), `store` (`Id`, `Name`, `Enabled`, `Url`, `Path` go to the toml entry, `Option` goes to `[provider.options]`, `Credential` goes to the credential store, `Transient` is never saved), `default`, `help`, `required`, `choices`, a number range, `must_exist`, `executable`, a default `port` and `internal` for values the UI sets itself.

The Add flow is `tv_core::sources::Editor`, a state machine with no GPU: pick a source (found servers and one card per type), fill the form, test, save. `Editor::add` and `Editor::edit` drive it and `Book` (add, edit, remove, enable, move up, sign out) writes `providers.toml` atomically with mode 0600. A malformed file is copied to `providers.toml.bak` and never overwritten. The Settings Sources screen and first boot setup both host this one flow (`view_sources.rs`, `view_setup.rs`). `Editor::detect` returns one effect per listed kind that declares discovery, and each answer is added to the Pick grid without moving the focus. Emby and Jellyfin both use UDP 7359 with their own question text, DLNA uses SSDP. Kinds without discovery just show as cards.

Spec fields per shipped type:

| type | fields |
|---|---|
| `jellyfin` | id, name, enabled, server address, username, password (never saved), saved sign in (credential), default quality cap, preferred audio and subtitle language, direct play. Quick Connect, password sign in, network discovery, library visibility |
| `emby` | same as Jellyfin without Quick Connect and discovery |
| `local_folder` | id, name, enabled, folder (picked from the app's own list), include sub folders, sidecar kind, Scan now |
| `radio` | id, name, enabled, station list file, radio-browser server, country and language filters, add one station by name and stream address |
| `dlna` | id, name, enabled, device description address, start container, find devices with SSDP |
| `remote` | id, name, enabled, program path, arguments |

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
| `iptv` | `iptv` | `url` of an M3U playlist, `path` of an XMLTV guide | playlist capped at 8 MiB and guide at 128 MiB, 60 second deadline. The caps come from a generated 5,000 channel guide of three days at 24 programmes a day with descriptions (105 MB) and a 5,000 channel playlist (0.86 MB). A playlist or guide address with a user name, password or token is kept in the credential store as `<id>.url` and `<id>.path`, and `providers.toml` holds only the host. Errors, the info panel and logs show the host only. `tools/satip/satip_epg.py` builds both files from a SAT>IP box whose address you pass with `--base` |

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
| `live.channels` | none | list of `{ item, number }` |
| `live.guide` | `channel` | list of `{ channel, title, start_secs, end_secs }` |

A method for an undeclared capability is answered with `unsupported`.

### Types and errors

JSON shapes are the serde output of the Rust types in `tv-core::media` and `tv-core::provider`, which are the schema of record. Enum values are snake case. `MediaKind` is a string, or `{ "other": "podcast" }`. A `MediaItem` carries `id` as `{ "provider": "...", "id": "..." }`, or a bare string that the launcher namespaces. Unknown fields are ignored.

Errors: `{ "error": "unauthorised" | "offline" | "not_found" | "unsupported" | "cancelled" | "timeout" }`, `{ "error": "rate_limited", "retry_after_secs": 30 }` or `{ "error": "other", "message": "..." }`.

The version is one integer. Adding an optional field or a method is not a version change. Removing or changing meaning is. The launcher supports the current version and the one before.
