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
