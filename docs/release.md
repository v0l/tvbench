# Release

A release is a pushed `v*` tag. `.github/workflows/release.yml` builds the webOS package and a `release` job attaches it with `SHA256SUMS`. A manual run of the workflow (`workflow_dispatch` with a `tag`) is a dry run: it builds everything and publishes nothing. The `build` job makes the Debian packages and the `image` job makes `tvbench-<version>-rpi5.img.xz` and `tvbench-<version>-rpi4.img.xz` from the arm64 package with `scripts/build rpi5` and `scripts/build rpi4` (see [build.md](build.md)). A released image holds no root ssh key; a local build takes one from `TVBENCH_SSH_KEYS`.

## Jobs

| Job | What it does |
|---|---|
| `check` | fails unless the tag without its `v` equals the workspace version |
| `webos` | `scripts/build webos --release` (cross build, package, checks), then `scripts/webos-release.sh <tag>` |
| `release` | only on a tag push: merges the artifacts, writes `SHA256SUMS` for every file, publishes with generated notes |

`scripts/webos-release.sh` refuses a tag that differs from the workspace version, or an ipk whose `control` or `appinfo.json` version differs from it. It writes to `dist/webos`:

| File | Content |
|---|---|
| `tvbench-<tag>-webos-armv7.ipk` | the package from `dist/webos` |
| `tvbench-<tag>-webos-armv7.ipk.sha256` | its sha256 |
| `tvbench-webos-icon.png` | the 130x130 icon the manifest and the Homebrew listing point at |
| `io.v0l.tvbench.manifest.json` | the Homebrew Channel manifest |

## webOS update in the app

On a webOS build the Settings Updates row reads the GitHub release feed (`releases/latest` of `v0l/tvbench`). A newer stable release that has the ipk and `SHA256SUMS` makes the row say "Update available". OK asks again to confirm, then:

1. the ipk is downloaded to `update/new.ipk` in the data directory (`/media/developer/tvbench`, or `TVBENCH_WEBOS_DATA_DIR`),
2. its sha256 must equal the line for its name in `SHA256SUMS` of the same release, else it is deleted and nothing is installed. There is no detached signature on webOS: the checksum comes over HTTPS from the release, the same trust as the download itself,
3. the previous ipk is kept as `update/previous.ipk` (the one kept after the last good start, else downloaded from the previous release and hashed the same way). Without it the update does not start,
4. a `trial` file is written and the ipk is installed with `luna-send luna://com.webos.appInstallService/dev/install`, the call `scripts/webos-install.sh` uses. A failed call reinstalls the previous ipk and removes the trial.

On the next start the app counts the start in `trial`. The first presented frame writes `started-ok`, moves the new ipk to `installed.ipk` and deletes the old one. If the app starts a second time before that, the new version is judged broken and `previous.ipk` is installed. The TV firmware is never touched. Tests are `crates/tv-update/tests/webos.rs`, with a fake feed and a fake installer.

## Homebrew Channel

`io.v0l.tvbench.manifest.json` has `id`, `title`, `version`, `type`, `iconUri`, `manifestUri`, `ipkUri`, `ipkHash.sha256` and `rootRequired` (false), plus the `manifestUrl` and `ipkUrl` spellings the channel source also reads. The format is the one the channel reads from a repository entry, taken from the channel's source and the `webosbrew-gen-manifest` tool, not from a published schema, so check the first import in the channel.

To list tvbench, the owner does one of these, by hand:

- host the manifest and point a repository `packages` entry at its `manifestUri`, then add the repository in Homebrew Channel under Settings, Repositories,
- or ask the community repository (`repo.webosbrew.org`) to add the app with a `packages/io.v0l.tvbench.yml` whose `manifestUrl` is `releases/latest/download/io.v0l.tvbench.manifest.json`, following its own contribution guide.

The listing's screenshots are the demo library pictures, which carry no studio artwork: [home](media/home.webp), [details](media/details.webp), [player](media/player.webp), [live](media/live.webp) and [search](media/search.webp). Their addresses are in the listing, so do not move or rename them.

Nothing in the repository opens a pull request or posts anywhere.
