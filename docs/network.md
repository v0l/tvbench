# Network status and source retry

The launcher does not wait for the network at boot. It must show a screen with no cable plugged in. Instead it watches the network and retries sources by itself.

## What is read

`tv_core::network::LinuxProbe` reads, once per second, driven by the frame tick (no thread):

- `/sys/class/net/*/carrier` and `operstate` per interface. `lo`, `docker*`, `veth*`, `br-*`, `virbr*`, `tun*` and `tap*` are skipped. An interface with a `wireless` directory counts as Wi-Fi.
- `/proc/net/fib_trie` for IPv4 addresses (host LOCAL entries, not loopback or link local).
- `/proc/net/route` for a default route (destination 0, flags up and gateway).

The network is up when an interface has carrier and is up, an address is assigned and the default route goes out of a live interface. A change is reported only when the whole state differs between two reads, so a flap inside one poll interval is not seen. There is no netlink listener: polling once per second gives at most one second of latency, which is enough for a retry that then takes a health check to finish.

## Retry rules

1. When the network state changes while a source is failing and the network is up, Home reloads at once with the focus kept, and Settings rechecks the failed sources.
2. While the network is up and a source still fails, the retry waits the provider timeout (15 s), then doubles: 15, 30, 60, 120, 240, then 300 seconds. 300 seconds is the cap, a product choice. The wait resets on any successful load, on a network change and on a source change.
3. While the network is down nothing is retried. The state is shown once and the next change triggers the reload.
4. Select on the empty Home screen retries at once.

## Reason texts

| Situation | Text |
|---|---|
| No adapter | No network, no network adapter |
| Wired, no carrier | No network, cable unplugged |
| Wi-Fi only, no carrier | No network, Wi-Fi not connected |
| Carrier but no address | No network, waiting for an address |
| Address but no default route | No network, waiting for the router |
| Name lookup failed | Cannot reach HOST, name not found |
| Connection refused | Cannot reach HOST, connection refused |
| Timed out | Cannot reach HOST, timed out |
| Sign in refused | Signed out |

HOST is the host and port of the source address, without credentials. Home also shows a slim banner, "No network. Waiting for it.", under the tab bar while the network is down. It goes away when the link is back. Settings Sources rows show the same text instead of Unreachable.

## What the launcher may do to the network

The launcher runs as `tvbench`, a system user with no logind session, so polkit treats it as neither local nor active. Measured on 24 Dec in a Debian 13 amd64 VM with a simulated Wi-Fi radio (NetworkManager 1.52.1-1, polkitd 126-2, `auth-polkit` at its default of true), from a systemd service with the launcher's user and groups. NOT measured on a Pi: the box did not answer on the network that day.

| `nmcli general permissions` as the launcher | Result |
|---|---|
| `network-control`, `settings.modify.system`, `settings.modify.own`, `settings.modify.hostname`, `wifi.scan` | `auth`, which nobody can answer, so refused |
| `enable-disable-wifi`, `enable-disable-network` | `no` |

| Command as the launcher | Result |
|---|---|
| `nmcli device wifi connect SSID password PW` | exit 4, Not authorized to control networking |
| `nmcli device wifi rescan` | exit 1, not authorized |
| `nmcli radio wifi on` | exit 1, Not authorized to perform this operation |
| `nmcli device wifi list --rescan no` | works |

The Raspberry Pi OS Lite image 2026-12-05 that the box image is built from has the same polkit version, NetworkManager 1.52.1-1+rpt4, no rule of its own in `/etc/polkit-1/rules.d` and no `auth-polkit` setting. It also ships Wi-Fi switched off (`WirelessEnabled=false` in `/var/lib/NetworkManager/NetworkManager.state`, `rfkill default_state=0`), so nothing is listed until root turns the radio on.

The setup wizard therefore asks the root helper below for its join and its rescan, with the same requests as the Settings screen, and only reads the scan list and the wired link itself. The helper starts at boot from `multi-user.target` and does not depend on setup being done, so a box with no cable can join Wi-Fi on its first run. `auth-polkit=false` would let any local user edit any connection, so it is not used. `tvbench-wifi.service` (boot partition join) runs as root and turns the radio on itself. `tvbench wifi scan` and `tvbench wifi join SSID` run the wizard's two steps without a window.

## Settings, Network

Settings has a Network row that opens a screen with five parts: status (interfaces, link, speed or SSID with dBm and percent, address, gateway, DNS, MAC, device name, and Internet reachable), Wi-Fi (scan sorted by signal, Secured or Open, Saved, connect, forget, disconnect, hidden network), Addressing (Automatic or Manual, Apply, a keep prompt), Device name, and Test connection.

Internet reachable is Yes only when a TCP connect to the default gateway and to the first DNS server on port 53 gets an answer (open or refused). No third party host is contacted. Test connection lists Link, Address, Router and Name server one by one, then each enabled source with the reason text from the table above.

Status is read by the launcher with read only `nmcli -t` calls, `/sys/class/net/*/carrier` and `speed`, and `/proc/net/wireless`. Every job has a timeout (20 s for status, 10 s for a scan), and a change that gets no reply from the helper in 45 s ends with an error, so the screen cannot hang.

## The root helper

`tvbench-net.service` runs `/usr/bin/tvbench-net` as root. The launcher writes `/run/tvbench/net-request` (one line, at most 512 bytes, mode 0600, renamed into place) and, for a join, the password in its own file `/run/tvbench/net-secret` (0600, at most 64 bytes). The helper polls the directory, reads and deletes both, and writes `/run/tvbench/net-reply` and `/run/tvbench/net-saved` (the saved Wi-Fi names), owned by `tvbench`.

A request is `ID VERB ARGS`. The helper refuses and deletes, running nothing, any request that is not a regular file (symlinks are never followed), is owned by a user other than root or `tvbench`, is older than this boot, is longer than 512 bytes, holds a control character, has extra lines or arguments, or fails the checks below.

| Verb | Check | Root runs (fixed argv, no shell) |
|---|---|---|
| `wifi-rescan` | none | `nmcli radio wifi on`, then `nmcli device wifi rescan` |
| `wifi-connect SSID` | 1 to 32 bytes, no control character, not starting with `-`; password file 1 to 64 bytes | with a password: `nmcli connection add type wifi con-name SSID ssid SSID wifi-sec.key-mgmt wpa-psk wifi-sec.psk-flags 0`, then `nmcli --wait 30 connection up id SSID passwd-file F`; a saved network with no new password: `connection up id SSID`; an open network: `device wifi connect SSID` |
| `wifi-connect-hidden SSID` | same | the same with `hidden yes` |
| `wifi-forget NAME` | same as SSID, and NAME must be a saved Wi-Fi profile | `nmcli connection delete id NAME` |
| `wifi-disconnect` | a connected Wi-Fi device must exist | `nmcli device disconnect DEV` |
| `set-ip dhcp` | an active connection must exist | `nmcli connection modify id P ipv4.method auto ...` then `connection up` |
| `set-ip static A/P GW [DNS] [DNS]` | IPv4 literals, prefix 8 to 30, gateway in the same subnet, not 0.0.0.0, loopback, multicast, link local, network or broadcast address, at most two DNS | `connection modify id P ipv4.method manual ipv4.addresses A/P ipv4.gateway GW ipv4.dns D` then `connection up` |
| `set-hostname NAME` | 1 to 63 letters, digits and hyphens, no leading or trailing hyphen | `nmcli general hostname NAME` |
| `confirm`, `revert` | a change must be pending | keep it, or restore it now |

A SSID such as `a;b`, `$(id)` or `x -x` is passed as one argument and never interpreted. The password never appears on any command line: the helper writes it to `/run/tvbench-net-psk` (mode 0600, `wifi-sec.psk:PASSWORD`), nmcli reads it through `passwd-file`, and the helper deletes it as soon as nmcli returns. A failed join deletes the half made profile.

## The revert timer

A `set-ip` reads the current IPv4 settings of the active profile, applies the new ones and replies `pending` with 20 seconds. If no `confirm` arrives within 20 seconds the helper itself restores the saved settings and brings the profile up again, and replies `reverted`. The timer is in the helper, not the launcher, so it fires even when the launcher is gone or the box lost its address. A second `set-ip` while one is pending cancels the first timer and keeps the original settings as the ones to revert to. The pending change is written to `/run/tvbench-net-pending`, so if the helper restarts inside the window it restores on start. The screen counts down from 20 and Back during the prompt reverts at once.

## Checks

`cargo test -p tv-core net` covers the grammar with hostile input, the fixed argv on a fake nmcli, the timer with a fake clock, a helper run against a fake nmcli script, and status parsing from recorded `nmcli -t` output (Ethernet up, Wi-Fi up, both, none, hidden SSID, an SSID with a colon and a space). `cargo test -p tv-app --test network_settings` covers the screen flows with a fake backend and the layout at the eight window sizes, 390x844 and 1278x1390. `scripts/test-boot-units.sh` checks the unit. Hardware results are in `status.md`.

## Network settings

Settings, `Network` opens a screen with five pages: status, Wi-Fi, addressing, the device name and a connection test. Back from the status page returns to Settings. The screen is hosted by `App` like the sources editor, `view_settings` only returns `Outcome::OpenNetwork`. The text entry reuses the on screen keyboard of the sources editor, so the remote, the pointer and the phone remote text entry all type into it. The password field is masked and the keyboard `Show` key reveals it.

### The helper

`tvbench-net.service` runs `/usr/bin/tvbench-net` as root. It polls `/run/tvbench` every 250 ms for a request file written by the launcher, the same pattern as the power and ssh requests. The files are in tmpfs, owned by `tvbench`, mode 0600, written to a temporary name and renamed so they appear whole.

| File | Writer | Content |
|---|---|---|
| `net-request` | launcher | one line: request id, a verb and its arguments |
| `net-secret` | launcher | the Wi-Fi password, one line, read only by `wifi-connect` |
| `net-reply` | helper | `id`, `event` (done, failed, pending, confirmed, reverted), `revert_secs`, `message` |
| `net-saved` | helper | names of saved Wi-Fi profiles, one per line |
| `/run/tvbench-net-pending` | helper | the previous address settings while a change waits for confirmation |

The request grammar is fixed and parsed in `tv-core/src/netctl.rs`. The helper runs only the argv below, with no shell and no text taken from the file except the validated arguments.

| Verb | Root runs (nmcli) |
|---|---|
| `wifi-rescan` | `radio wifi on`, then `device wifi rescan` |
| `wifi-connect SSID` | `--wait 30 device wifi connect SSID password PW` (no password: `connection up id SSID` for a saved network, else an open connect) |
| `wifi-connect-hidden SSID` | the same with `hidden yes` |
| `wifi-forget NAME` | `connection delete id NAME`, only for a saved Wi-Fi profile |
| `wifi-disconnect` | `device disconnect DEV` for the connected Wi-Fi device found by the helper |
| `set-ip dhcp` | `connection modify id ACTIVE ipv4.method auto ...` then `connection up id ACTIVE` |
| `set-ip static ADDR/PREFIX GATEWAY [DNS1 [DNS2]]` | `connection modify id ACTIVE ipv4.method manual ipv4.addresses ... ipv4.gateway ... ipv4.dns ...` then `connection up` |
| `set-hostname NAME` | `general hostname NAME` |
| `confirm` | nothing, keeps a pending change |
| `revert` | restores the previous settings now |

The active profile is chosen by the helper from `nmcli connection show --active`, wired first, never named by the launcher.

### What the helper refuses

The file is deleted in every case and nothing is run: a line over 512 bytes, a control character, an unknown verb or extra arguments, a request id that is not digits, an SSID or profile name that is empty, over 32 or 64 bytes or starts with `-`, a hostname that is not letters, digits and hyphens with no hyphen at either end and 1 to 63 long, an address that is not an IPv4 literal, a static address that fails the table (0.0.0.0, loopback, multicast, link local, network or broadcast address, gateway outside the subnet, prefix outside 8 to 30), a password with a control character or over 64 bytes, a symbolic link or anything that is not a regular file, an owner that is neither root nor `tvbench`, and a file older than this boot. The password file is deleted after every request.

### The revert timer

A static or DHCP change is applied at once, and the helper keeps the previous ipv4 settings of that profile. If no `confirm` arrives within 20 seconds the helper itself restores them and brings the profile up again. The timer lives in the helper, not in the launcher, so a launcher that crashed or lost its screen still gets the old address back. A second change while one is pending cancels the first timer and keeps the original settings as the one to go back to. The pending state is written to `/run/tvbench-net-pending`, so a helper restart during the window reverts on start. The screen shows `Keep these settings?` with a countdown, Select keeps, Back or the second row goes back now.

### Reading

Status is read by the launcher without root: `nmcli -t` for devices, addresses, gateway, DNS and the scan list, `/sys/class/net/*/carrier` and `speed`, `/proc/net/wireless` for dBm and `/proc/sys/kernel/hostname`. Wi-Fi signal percent comes from the scan list. `Internet reachable` is Yes only when a TCP connect to port 53 of the gateway and of the first DNS server answers (a refused connect counts as an answer). No third party host is contacted. Reads and the scan run in jobs with a timeout, a request waits at most 45 seconds for the helper, so the screen cannot hang.

### Connection test

The test row runs, in order, link, address, router, name server (the reason texts of the table above for a missing link) and then every enabled source through its health check, one result each. A step that fails stops the network steps after it.

### Checks

`cargo test -p tv-core net` covers the grammar with hostile input, the fixed argv on a fake nmcli, the revert timer on a fake clock, the status parsers on recorded nmcli output and the helper on a fake `nmcli` script in a temporary directory. `cargo test -p tv-app --test network_settings` drives the screen against a fake backend at the eight sizes of testing.md, 390x844 and 1278x1390. No test runs the real nmcli.
