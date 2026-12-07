# Providers

A provider is a source of media: a Jellyfin server, a folder on disk, a DLNA box. The launcher knows only the traits in `tv-core::provider`. Adding a provider means adding a module or crate that implements them and registers a factory. Nothing in `tv-render`, the focus engine or the screens changes.

## Acceptance rule

Providers are for services the user owns, and for free or licensed content. No torrent, debrid or pirated sources, ever. This is a project non goal and a pull request that adds one is closed.

## Traits

`Provider` is the identity: `id`, `display_name`, `icon`, `capabilities`, `auth_state`, `health`. It also hands out the capability objects, each optional:

| Capability | Trait | What it gives |
|---|---|---|
| Browse | `Browse` | sections, home rows, paged items |
| Search | `Search` | paged search results |
| Details | `DetailsCap` | an item with children (seasons, episodes, tracks) and similar items |
| Playable | `Playable` | one or more streams with audio, subtitle tracks, chapters and a resume position |
| Progress | `Progress` | report position, set watched, set favourite |
| Live | `Live` | channels and a programme guide |

A provider that lacks a capability returns `None` from the accessor and the UI hides the matching action. The conformance suite checks that `capabilities()` and the accessors agree.

## Media model

`MediaKind` is Movie, Show, Season, Episode, Anime, Music, Album, Track, Photo, Channel, Collection or `Other(String)`. Anime is its own kind with absolute and per season numbering and sub or dub tags. Ids are `provider:id`, so two instances of one type never clash. Metadata is optional and typed. Artwork is a set of typed images (poster, backdrop, logo, thumb) with a url, a blurhash and a seed. An image with no url gets a generated placeholder from its seed.

The UI renders by kind and capability: a movie card shows runtime, a show card the next episode, an anime card the episode count and sub or dub tags, an album card the track count. It never branches on a provider name.

## Calls, cancellation and errors

Every call is async and takes a `Ctx` with a request id, a timeout and a `CancelToken`. The app runs calls off the UI thread and cancels a call when the screen that asked for it goes away. Long lists page with an opaque cursor. Errors are typed: `Unauthorised`, `Offline`, `NotFound`, `RateLimited`, `Unsupported`, `Cancelled`, `Timeout`, `Other`. Every screen has a state for each.

## Registry and configuration

Providers are listed in a TOML file:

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

Several instances of one type can run. `credentials` is a reference into the credential store, never a secret: the parser refuses a `password`, `token`, `api_key`, `secret` or `access_token` key. Secrets live in the OS keychain on a desktop and in a 0600 file on the box.

The Home screen merges rows from every enabled provider. Continue watching and Next up are one row across providers. Collection rows stay per provider and carry the provider name when more than one is active. Each card carries a source badge. The settings screen adds, removes, tests and reorders providers.

## Config spec: required for every provider type

Every type is registered with `Registry::register_type(spec, factory)`. The `ConfigSpec` (in `tv_core::sources`) is not optional: a type cannot be registered without one, and `crates/tv-providers/tests/config_specs.rs` fails when a spec has a field with no label or help, a secret field stored in `providers.toml`, a credential field that is not a secret, or a listed type with no connector. `Registry::config_spec(type)` returns it.

A spec holds: `kind`, `title`, `description` (one line shown in the Add list), `icon` key, `sign_in` styles (`None`, `UserPassword`, `QuickConnect`, `Token`), an optional `discovery` (label and kind label, filled by `Connector::discover`, which returns `Found` entries with the values to fill in), `listed` (false for built in test libraries), `libraries` (show library visibility rows), `require_any` groups, `actions`, and ordered `fields`.

A field has `key`, `label`, `kind` (`Text`, `Url`, `Path`, `Folder`, `Secret`, `Choice`, `Toggle`, `Number`), `store` (`Id`, `Name`, `Enabled`, `Url`, `Path` go to the toml entry, `Option` goes to `[provider.options]`, `Credential` goes to the credential store, `Transient` is never saved), `default`, `help`, `required`, `choices`, a number range, `must_exist`, `executable`, a default `port` and `internal` for values the UI sets itself.

The Add flow is `tv_core::sources::Editor`, a state machine with no GPU: pick a type, fill the form, test, save. `Editor::add` and `Editor::edit` drive it and `Book` (add, edit, remove, enable, move up, sign out) writes `providers.toml` atomically with mode 0600. A malformed file is copied to `providers.toml.bak` and never overwritten. The Settings Sources screen is only one host of that flow (`view_sources.rs`), so first boot setup can reuse the same `Editor` for any type.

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

## Extension without recompiling

Three options were weighed.

1. Rust crates compiled in, one feature flag per provider. Simple, fast, typed. Needs a rebuild to add one.
2. Out of process providers speaking JSON over a Unix socket or HTTP. Any language, separate packages, a crash cannot take the launcher down. Costs a process and a protocol to keep stable.
3. WASM components. Sandboxed and portable, but the component tooling and async story are still moving and a media provider needs network and file access anyway.

Decision: (1) now, with the trait boundary shaped so (2) is a thin adapter, a `RemoteProvider` that translates each trait method to a protocol message. The protocol is written down in `docs/provider-protocol.md`. (3) is not planned. `RemoteProvider` is built (`crates/tv-providers/src/remote.rs`), speaks the protocol over a Unix socket and runs the same conformance suite as every other provider against a separate process.

## Shipped providers

Each is a cargo feature of `tv-providers` and passes the conformance suite against a fake server written in its test, with no network.

| type | feature | config | notes |
|---|---|---|---|
| `jellyfin` | `jellyfin` | `url`, `credentials` | credentials entry is `user_id:token` |
| `emby` | `emby` | `url`, `credentials` | same client as Jellyfin with an Emby flavor: `/emby` path prefix, `X-Emby-Authorization` header and Emby user data paths |
| `local_folder` | `local-folder` | `path` | sidecar json or nfo |
| `radio` | `radio` | `path` to a station list, or `url` of a radio-browser server | Music kind, one stream url per station, free to air only. The list is an m3u with EXTINF lines or lines of `name \| url \| genres` |
| `dlna` | `dlna` | `url` of the device description, or none to find a MediaServer with SSDP | ContentDirectory Browse and Search, resources with http-get become streams |
| `remote` | `remote` | `path` to a program | out of process |

Plex is not built. Emby shares the whole Jellyfin module: only the base path, auth header name and two url shapes differ.

## Conformance suite

`tv-core::provider_tests::run_all` runs against any provider with a `Fixture`: identity and capability agreement, paging that matches one big page, search hit and miss, details of each kind, stream resolution, a progress round trip, error mapping and cancellation. Demo passes it offline in CI. Jellyfin and LocalFolder run the same suite.
