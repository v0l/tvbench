# Privacy

tvbench has no account, no telemetry and no ads. The box never contacts a tvbench server, because there is none. It does not report crashes, usage, the media you watch or the devices on your network.

The only network traffic first boot setup creates is a UDP broadcast on your local network, port 7359, which asks "Who is JellyfinServer?" and is answered only by Jellyfin servers on the same network, and HTTP requests to the Jellyfin server you choose (its public info, Quick Connect and sign in). Wifi setup talks to NetworkManager on the box itself. The server address and the sign in token are stored on the box: the address in `providers.toml`, the token in `credentials.json` with mode 0600, and never in the TOML. Your password is sent to your own server once and is not kept.
