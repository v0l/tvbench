# Phone remote

The box runs a small control service so a phone on the same network can act as a remote. It is part of the launcher process, in `crates/tv-remote`, and the web page it serves is built from `crates/tv-remote/web` (TypeScript, bun, Vite, Preact) and embedded in the binary.

## What it exposes on the LAN

| Item | Value |
|---|---|
| Port | 8095, TCP |
| Bind address | `0.0.0.0` (every interface) unless `TVBENCH_REMOTE_BIND` names one, for example `127.0.0.1:8095` |
| Transport | plain http, no TLS |
| Secret | the 6 digit pairing code shown on the TV on the Phone remote page in Settings, also carried by the QR code there |
| Off switch | `TVBENCH_REMOTE=0` binds nothing |

Anyone on the network can load the web page and see that the box is a tvbench. Everything else needs a token. The only way to get a token is to type the pairing code. Because the traffic is plain http, someone who can sniff your network while a phone pairs or controls the box can read the code and the token. Use it on a network you trust.

## Pairing

1. Open Settings on the TV and press OK on the Phone remote row. The page shows a QR code, `Code 123456` and the address.
2. Scan the QR code with the phone: the page opens and pairs by itself. Or open the address on the phone and type the code.
3. The box answers with a 128 bit random token. The phone keeps it in local storage and sends it as a bearer token.
4. The code changes as soon as a pairing succeeds, so one code pairs one phone.

## Limits

- Five wrong codes in a row make the box pick a new code and answer 429. The attacker has to start again and the TV shows the new code.
- A token has no expiry. It lasts until you press OK on "Forget paired phones" on the Phone remote page, which forgets every paired phone. Tokens are stored in `remote.json` in the config directory with mode 0600.
- Request bodies are limited to 4096 bytes, typed text to 256 characters, the command queue to 256 entries and a volume step to 100.
- The service does not log request bodies and sends nothing outside the local network.

## Commands

Direction keys, select, back, home, text, backspace, play and pause, volume steps and mute. The TV publishes whether a text field is open, whether video is playing, the volume and mute, which the phone polls every 2 seconds.

## Screenshots

Stills at 390x844, 412x900, 360x640 and 1280x800 are made by `crates/tv-remote/web/scripts/shots.ts` against a running service into `target/shots`.
