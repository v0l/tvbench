# Providers

A provider is a source of media: a Jellyfin server, a folder, a DLNA box. The launcher knows only the traits in `tv-core::provider`. A new provider is a module or crate that implements them and registers a factory. Nothing in `tv-render`, the focus engine or the screens changes.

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

Home merges rows from every enabled provider. Continue watching and Next up are one row across providers, and each card carries a source badge.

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

## Write one

1. Implement `Provider` and the capabilities you have in a module of `tv-providers` behind a feature.
2. Register a factory in `register_all`.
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
