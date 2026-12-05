# Provider protocol, version 1

How an out of process provider talks to the launcher, so a provider can be written in any language. A `RemoteProvider` in the launcher (`crates/tv-providers/src/remote.rs`) maps each trait method in `docs/providers.md` to one request. The Unix socket transport is implemented and passes the conformance suite against `tvbench-demo-provider`, a small provider process in the same crate that serves the Demo library over this protocol. The HTTP transport and the Windows named pipe are specified but not implemented. A provider is enabled in `providers.toml` with `type = "remote"` and `path` set to the program to start.

The launcher opens one connection per request and a second short connection to send `cancel`, so a provider may answer requests concurrently and must keep serving new connections.

## Transport

Newline delimited JSON over a Unix domain socket (a named pipe on Windows) or over HTTP POST to `/rpc`. The launcher starts the provider process, passes the socket path in the `TVBENCH_PROVIDER_SOCKET` environment variable and the configured values as `TVBENCH_PROVIDER_CONFIG` (JSON). Credentials are fetched by the provider through the `credential` request, never put in the environment.

## Envelope

Request:

```json
{ "v": 1, "id": 17, "method": "browse.row_items", "params": { "row": "latest", "page": { "cursor": null, "limit": 20 } } }
```

Response, exactly one per request:

```json
{ "v": 1, "id": 17, "result": { "items": [], "total": 0, "next": null } }
```

or

```json
{ "v": 1, "id": 17, "error": { "error": "not_found" } }
```

Cancel a request in flight with `{ "v": 1, "method": "cancel", "params": { "id": 17 } }`. The provider answers the original request with the `cancelled` error. Each request also carries `timeout_ms` in params when the launcher wants a limit.

## Handshake

First request from the launcher: `hello` with `{ "versions": [1] }`. The provider answers with `{ "version": 1, "id": "...", "display_name": "...", "icon": "...", "capabilities": ["browse", "search"] }`. A provider that supports none of the offered versions answers with the error `unsupported`, and the launcher shows it as incompatible.

## Methods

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

A method for a capability the provider did not declare is answered with `unsupported`.

## Types

The JSON shapes are the serde output of the Rust types in `tv-core::media` and `tv-core::provider`, and those types are the schema of record. Enum values are snake case. `MediaKind` is a string, or `{ "other": "podcast" }` for a kind the launcher does not know. A `MediaItem` carries `id` as `{ "provider": "...", "id": "..." }`, but a remote provider may send its own bare id as a string and the launcher namespaces it. Unknown fields are ignored so a newer provider works with an older launcher inside one protocol version.

## Errors

`{ "error": "unauthorised" | "offline" | "not_found" | "unsupported" | "cancelled" | "timeout" }`, `{ "error": "rate_limited", "retry_after_secs": 30 }` or `{ "error": "other", "message": "..." }`.

## Versioning

The version is one integer. Adding an optional field or a method is not a version change. Removing or changing the meaning of anything is. The launcher supports the current version and the one before it.
