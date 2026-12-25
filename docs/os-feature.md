# The os feature

Everything that manages the operating system of a tvbench box lives behind one Cargo feature, `os`, in `crates/tv-app` (and `tv-core`, which `tv-app/os` turns on). It is off by default and is not part of `default`, `desktop`, `webos` or `ios`. Without it the code is not compiled, so a desktop build, the webOS build, the iOS build and the plain `tvbench` package for another distribution cannot show or run any of it.

## Why it is off

A person running tvbench on their own computer or TV must never get a Wi-Fi keyboard at first run, an Install updates button that runs apt as root, a reboot action, or a program that claims the HDMI input. Those belong to the tvbench OS image, where tvbench is the whole system. The gate is a compile time `cfg`, not a runtime check, so the strings, the dependencies and the entry points are absent from the binary.

## What it gates

`tv-app` modules: `cec_link`, `direct_boot`, `direct_display`, `direct_run`, `display_backend`, `drm_device`, `drm_hdr`, `hdmi_link`, `kms_scanout`, `libseat`, `link_watch`, `os_updates`, `power_health`, `view_power`, `present`, `setup_net`, `wifi_cli`, `ssh_info`, `uevent`, `view_network`.

`tv-core` modules: `cec`, `cec_monitor`, `netctl`, `netengine`, `netfake`, `nethelper`, `netstatus`, `netsys`, `power_request`, `ssh_switch`.

Inside shared files:

- `device_input`: the evdev reader (`DeviceInput`, `watch_paths`). `InputRouter::from_env` reads no devices without the feature.
- `view_setup` and `tv_core::setup::machine`: the Wi-Fi screens (scanning, list, password, connecting, failed), their actions and replies, and the link grace timer. Without the feature the machine goes straight to the source grid on every path (first run, no link, link down, link change) and Back from the grid does not return to a Wi-Fi list.
- `setup_boot`: the system network (`nmcli` to read, the `tvbench-net` helper to change) and the test networks. Without the feature setup assumes a wired link and never asks the system.
- `settings_registry` and `view_settings`: the rows Wi-Fi and address, Check for updates, Install updates, Restart to finish, Install security updates automatically, Last update result, HDMI control (CEC), HDMI input and Display link. Without them Remote and network keeps only the phone remote, and System and updates keeps only the app update row in its Updates section.
- `app`: the OS update poll, the CEC refresh, the network view and the network backend. `network_off.rs` stands in for `view_network` so the screen code compiles unchanged.
- `window`, `main`: the HDMI state file reads and the direct display start with fallback.
- `power_gate`: the metered check that calls `nmcli`. Without the feature a connection is never reported as metered.
- Binaries: `tvbench-cec`, `tvbench-net`, `tvbench-power` and `tvbench-splash` need `os`. The `tvbench-apt-helper` crate is an optional dependency of `tv-app`, and `drm` and `libc` are optional dependencies enabled only by `os`.

## What it does not gate

Providers, library, metadata, playback, Live TV, logging, the app preference screens (quality, audio, subtitles, deinterlace, HDR output, overscan, screensaver) and the app update check display. The webOS self update (`webos_update.rs`, `tv_update::webos`) installs the app itself through the Homebrew Channel manifest. That is an app level install, not OS management, so it stays behind the `webos` target feature. The flash tools `tvbench-flash` and `tvbench-usb` are host tools that write images and are not part of the app, so they are left as they are.

## Features

`direct-drm` implies `os`: a direct display build on a Pi is the OS and needs the launcher, libseat and DRM code. A developer who wants only the window path builds with the default features or `--features os` on a desktop.

## Builds

| Build | Command | Result |
|---|---|---|
| desktop, webOS, iOS | default, `--no-default-features --features webos`, `--features ios` | no OS code |
| tvbench OS | `cargo build -p tv-app --features direct-drm` or `--features os` | OS code present |

`scripts/build-deb.sh` builds two packages. `tvbench` is built without `os` and holds the window binaries only. `tvbench-os` is built with `direct-drm`, holds the launcher, the helpers, the units and the apt helper, and conflicts with and replaces `tvbench`. The image installs only `tvbench-os`. `scripts/check-deb.sh` fails if the plain package holds any OS file or any of the strings `nmcli`, `tvbench-cec` or `tvbench-apt-helper` in its binary (`cec-ctl` lives only in the `tvbench-cec` binary, which the plain package does not ship), or if the OS package lacks them. `scripts/check-os-binary.sh` prints the same string check for any single binary.

## Tests

Run both configurations, single threaded: `cargo test -p tv-core -p tv-app -- --test-threads=1` and the same with `--features os`. Tests of OS code are gated with the code. The tests that only make sense without the feature assert that the setup machine never enters a Wi-Fi step on any path and that the registry lists no OS row and no empty category. `scripts/check-docs.sh` fails if a module gated in a `lib.rs` is missing from this page.
