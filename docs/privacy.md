# Privacy

tvbench has no account, no telemetry and no ads. The only tvbench server is the package repository: a box running the tvbench OS image asks https://apt.v0l.io for package updates, as it asks the Debian and Raspberry Pi repositories, and sends nothing but the request. It does not report crashes, usage, the media you watch or the devices on your network on its own.

A problem report is sent only when you run `tvbench report`. It holds the words you typed, the device report (version, operating system, graphics card, decoders, audio outputs), the count of sources by type, and the log files. Before anything is packed, passwords, tokens, server addresses, IP addresses and your user name are removed; `tvbench report --dry-run DIR` writes exactly what would be sent so you can read it first. The bundle is encrypted on the device, the encrypted file is uploaded to nostr.download, and the key to open it is sent as a Nostr gift wrapped message to the developer's key (`npub1v0lxxxxutpvrelsksy8cdhgfux9l6a42hsj2qzquu2zk7vc9qnkszrqj49`) through public relays. The upload and the wrapped message are each signed with a one time key, so the file server and the relays cannot tell which device sent a report or link two reports. Inside the encrypted message the report is signed with a key made on the device and kept there, so the developer can tell that two reports came from the same device; that key never leaves the device and is left out of a config export.

The only network traffic first boot setup and the Add source screen create on their own is discovery on your local network, started while the source grid is on screen. Every packet is listed here, and none of them leaves the LAN or goes to the internet:

| Kind | Packet | Sent to | Answered by |
|---|---|---|---|
| Jellyfin | UDP broadcast "Who is JellyfinServer?" | 255.255.255.255 port 7359 | Jellyfin servers |
| Emby | UDP broadcast "who is EmbyServer?" | 255.255.255.255 port 7359 | Emby servers |
| DLNA and UPnP | SSDP multicast `M-SEARCH` for `urn:schemas-upnp-org:device:MediaServer:1` | 239.255.255.250 port 1900 | media servers, NAS boxes, routers |

Kinds with no discovery (folder, radio, provider program) send nothing and appear as plain cards. After you pick a source, tvbench makes HTTP requests only to the address you chose (its public info, Quick Connect and sign in, the test button). Wifi setup talks to NetworkManager on the box itself. The server address and the sign in token are stored on the box: the address in the provider list and the token in the secrets table, both in `config.db` (mode 0600 in a 0700 directory), and never in an export unless asked for. Your password is sent to your own server once and is not kept. Skipping setup records a setup done flag in `config.db` and nothing else.

The phone remote (see [remote.md](remote.md)) listens on port 8095 over plain http on your local network. Pairing needs a 6 digit code shown on the TV. Five wrong codes in a row replace the code and are answered with 429. A paired phone keeps a random 128 bit token that never expires until you choose Forget in Settings, and the tokens are stored in `remote.json` with mode 0600. `TVBENCH_REMOTE=0` turns the service off.

Metadata services are off until you switch a source on and add your own key. Then the box sends the title and year it parsed from a file name to TMDB or TheTVDB, and fetches posters from their image hosts. Paths, source names and server addresses are never sent. See [metadata.md](metadata.md).
