# Apps

tvbench has no Play Store, no Google account and no Android runtime. What can run is decided by three rules.

1. Own sources run inside the launcher through the provider traits ([providers.md](providers.md)): Jellyfin first, then local files, DLNA and internet radio. They get the full home screen, details pages and the built in player.
2. Web apps are services with a browser site that plays without DRM. They open in a kiosk browser (Cog on WPE WebKit, set with `TVBENCH_BROWSER`) with one private profile folder per app, so logins and cookies never cross apps. The launcher keeps running underneath and returns when the browser closes.
3. Not supported is written down with the reason and shown on the row, so nobody wonders why a tile does nothing.

No torrent, debrid or pirated entry is ever listed. The parser refuses them and a change that adds one is closed.

Netflix, Disney+, Prime Video, Max, Apple TV+ and the Spotify web player need Widevine, a closed module Google licenses to device makers. The image does not ship it. The catalogue lists these as "Needs Widevine" and selecting one shows a message instead of a page that cannot play.

Whether a web app actually works on the box is tracked in [status.md](status.md). The verdicts below come from what each site needs.

| App | Kind | Verdict | Why |
|---|---|---|---|
| Jellyfin | source | Works | The main backend. |
| Local files | source | Works | A folder on the box or a USB drive. |
| DLNA servers | source | Works | Media servers on the local network. |
| Internet radio | source | Works | Station lists and the radio-browser directory. |
| YouTube | web | Partial | `youtube.com/tv` plays without a Google account. Purchased and Premium content needs Widevine. |
| Twitch | web | Partial | Live streams play. The site expects a mouse, so the remote drives a cursor. |
| PeerTube | web | Works | Open video sites, no DRM. The user picks an instance. |
| Internet Archive | web | Works | Public domain films and live music, no DRM. |
| Plex | web | Partial | Plays from your own server in the browser. Needs a Plex account and a cursor style remote. |
| Netflix, Disney+, Prime Video, Max, Spotify | web | Does not work | Widevine. |
| Apple TV+ | web | Does not work | A DRM module the image does not have. |

## The catalogue file

The built in list is `crates/tv-core/data/apps.toml`, parsed by `tv_core::apps::Catalogue`. A file named `apps.toml` in the config directory (`TVBENCH_CONFIG_DIR`) adds apps or replaces one with the same id, except that an entry marked `widevine = true` in the built in list can never be replaced. The same checks apply to the user file. A bad override is ignored with a log line and the built in list stays.

```toml
[[app]]
id = "peertube"
name = "PeerTube"
kind = "web"
url = "https://joinpeertube.org/instances"
verdict = "works"
note = "Open video sites with no DRM. Pick an instance."

[[app]]
id = "netflix"
name = "Netflix"
kind = "web"
url = "https://www.netflix.com/"
verdict = "no"
widevine = true
note = "Needs Widevine. The Pi 5 image has no Widevine module."
```

| Field | Rule |
|---|---|
| `id` | Lowercase letters, digits and dashes. Unique. Also the profile folder name. |
| `name` | Required. Shown on the tile. |
| `kind` | `web` (needs an `https://` `url`) or `source` (needs a `provider` type listed in [providers.md](providers.md)). |
| `verdict` | `works`, `partial` or `no`. |
| `widevine` | Optional, default false. If true the verdict must be `no`. |
| `note` | Required when the verdict is `no`. Shown under the focused tile. |

The parser rejects duplicate ids, missing fields, non https urls, a failing app with no reason, a Widevine app that claims to work, and any id, name, url or provider that names a torrent, debrid or piracy service. Tests are in `crates/tv-core/src/apps.rs`.

## Add an app

1. Add an `[[app]]` entry to `crates/tv-core/data/apps.toml`, or to your own `apps.toml` in the config directory.
2. Run `cargo test -p tv-core apps`. The parser tests reject a bad entry.
3. Update the table above.

## The launcher row

The last home row is "Apps", one 16:9 tile per entry. A tile shows the name, a chip (Built in, Web app, Web app limited, Needs Widevine) and, when focused, the note. Apps that do not work are dimmed with a red chip. Select does one of three things:

- built in source: opens Settings, where the source is added
- web app: starts the browser with the url and a private profile (`XDG_DATA_HOME`, `XDG_CACHE_HOME` and `XDG_CONFIG_HOME` under `<config>/browser/<id>`)
- does not work: shows the reason and starts nothing

If the browser is missing, a message says so. `tv_app::launch_app` holds the plan and a fake launcher used by `crates/tv-app/tests/apps_row.rs`.

The image has no browser yet, and web apps need a cursor or spatial navigation mode, because today the browser gets whatever keys the remote sends.
