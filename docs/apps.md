# Apps on a TV box without Google

tvbench has no Play Store, no Google account and no Android runtime. What can run is decided by three rules.

1. **Own sources** run inside the launcher through the provider traits: Jellyfin first, then local files, DLNA and internet radio. They get the full home screen, details pages and the built in player.
2. **Web apps** are services with a browser site that plays without DRM. They open in a kiosk browser (Cog on WPE WebKit, set with `TVBENCH_BROWSER`) with one private profile folder per app, so logins and cookies of one app never reach another. The launcher stays running underneath and comes back when the browser closes.
3. **Not supported** is written down, with the reason, and shown on the row so nobody wonders why a tile does nothing.

No torrent, debrid or pirated entry is ever listed. The parser refuses them (see below), and a pull request that adds one is closed.

## Why the DRM services fail

Netflix, Disney+, Prime Video, Max, Apple TV+ and the Spotify web player need Widevine. Widevine is a closed binary module that Google licenses to device makers. The Pi 5 image does not ship it, and shipping it would need an agreement with Google, which this project does not make. A web browser alone cannot play these services. The catalogue lists them as "Needs Widevine" so the limit is visible, and selecting one shows a message instead of opening a page that cannot play.

## Verdicts

| App | Kind | Verdict | Why |
|---|---|---|---|
| Jellyfin | built in source | Works | The main backend. |
| Local files | built in source | Works | A folder on the box or a USB drive. |
| DLNA servers | built in source | Works | Media servers on the local network. |
| Internet radio | built in source | Works | Station lists and the radio-browser directory. |
| YouTube | web app | Partial | Unverified, never run. The `youtube.com/tv` site plays without a Google account. Purchased and Premium content needs Widevine. Not yet tried on a Pi 5 with a TV remote. |
| Twitch | web app | Partial | Unverified, never run. Live streams play. The site expects a mouse, so the remote drives a cursor. |
| PeerTube | web app | Works | Unverified, never run. Open video sites, no DRM. The user picks an instance. |
| Internet Archive | web app | Works | Unverified, never run. Public domain films and live music, no DRM. |
| Plex | web app | Partial | Unverified, never run. Plays from your own server in the browser. Needs a Plex account and a cursor style remote. |
| Netflix | web app | Does not work | Widevine. |
| Disney+ | web app | Does not work | Widevine. |
| Prime Video | web app | Does not work | Widevine. |
| Max | web app | Does not work | Widevine. |
| Apple TV+ | web app | Does not work | DRM module the image does not have. |
| Spotify | web app | Does not work | The web player needs Widevine. |

Every web app verdict above is unverified. No browser is in the image and none has been run, so the verdicts come from what each site is known to need, not from a test. "Partial" means it should launch and the main use should work, with a stated limit. The Widevine verdicts are different: they follow from the image having no Widevine module.

### What to walk on a Pi 5

After a kiosk browser is in the image, on a Pi 5 with the real remote, for each of YouTube, Twitch, PeerTube, Internet Archive and Plex:

1. Select the tile on the Apps row. The browser opens full screen and the launcher stays running underneath.
2. Reach the site start page and play one video. Check that picture and sound work and that the box does not drop frames.
3. Move through the page using only the remote (arrows, Select, Back). Note where focus gets stuck.
4. Sign in where the app needs it, close the browser with Back or Home, open the app again and check the login survived.
5. Open a second app and check it is not signed in as the first (separate profile folders).
6. Change the verdict in `crates/tv-core/data/apps.toml` and this table to what happened.

## The catalogue file

The built in list is `crates/tv-core/data/apps.toml`, parsed by `tv_core::apps::Catalogue`. A file named `apps.toml` in the config directory (`TVBENCH_CONFIG_DIR`) adds apps or replaces one with the same id, except that an entry marked `widevine = true` in the built in list can never be replaced, so a user file cannot make a Widevine app claim to work. The same checks apply to the user file as to the built in one, so it cannot list a torrent, debrid or piracy entry. A bad override file is ignored with a log line and the built in list stays.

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
| `kind` | `web` (needs an `https://` `url`) or `source` (needs a `provider` type that exists in `docs/providers.md`). |
| `verdict` | `works`, `partial` or `no`. |
| `widevine` | Optional, default false. If true the verdict must be `no`. |
| `note` | Required when the verdict is `no`. Shown under the focused tile. |

The parser rejects duplicate ids, missing fields, non https urls, a failing app with no reason, a Widevine app that claims to work, and any id, name, url or provider that names a torrent, debrid or piracy service. The tests are in `crates/tv-core/src/apps.rs`.

## The launcher row

The last home row is "Apps", one 16:9 tile per catalogue entry. A tile shows the name, a chip (Built in, Web app, Web app limited, Needs Widevine) and, when focused, the note. Apps that do not work are dimmed and carry a red chip. Select does one of three things:

- built in source: opens Settings, where the source is added;
- web app: starts the browser with the url and a private profile (`XDG_DATA_HOME`, `XDG_CACHE_HOME` and `XDG_CONFIG_HOME` pointed at `<config>/browser/<id>`);
- does not work: shows a message with the reason and starts nothing.

If the browser is missing, a message says so. `tv_app::launch_app` holds the plan and a fake launcher used by tests, in `crates/tv-app/tests/apps_row.rs`.

Screenshots: `docs/screens/home_apps_1920x1080.png` and `docs/screens/home_apps_3840x2160.png`, made with `layoutshots out/apps WxH home_apps`. The `home_apps` scene also runs at every size in `stress_layout`.

## Not done yet

- The image has no browser. Adding a kiosk browser to the Buildroot config is its own issue (packages and licences to check) and needs a Pi 5 to check video decode and the remote.
- Web apps need a cursor or spatial navigation mode for the remote. Today the browser gets whatever the remote sends as keys.
