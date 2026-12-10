# webOS tuner

Whether tvbench on an LG C4 (OLED65C44LA, webOS 11.2.0) can play live TV from a SAT>IP box, and whether it can use the TV's own tuner. Nothing here has been run on the TV. Hardware state is in [status.md](status.md), the app design in [webos.md](webos.md) and [webos-play.md](webos-play.md), the tuner provider in [live-tv.md](live-tv.md).

## Question A: live TV from the SAT>IP box

The `sat` tuner provider is compiled into every build and talks plain HTTP to the box, so it needs nothing from the TV's own tuner. The path on the TV is the same as any other stream: the provider gives an MPEG-TS stream, the demuxer splits it, and the NDL path presents it. Status: not tried.

## Question B: the TV's own tuner

| Claim | Source | State |
|---|---|---|
| Live TV on webOS TV is a system app driven by system luna services, not an API of the app SDK | [Luna Service API introduction](https://webostv.developer.lge.com/develop/references/luna-service-introduction) lists the supported luna APIs for apps; the only TV one is TV Device Information, and no tuner, channel or broadcast API is listed | not tried on the C4 |
| A non system app can only call luna endpoints marked `public`, or endpoints of its own service. Root `luna-send` can call private ones, `luna-send-pub` only public ones | [webosbrew, Luna service bus](https://www.webosbrew.org/pages/luna-service-bus.html) | not tried on the C4 |
| The TV services the community has dumped are private. `com.webos.service.tv.teletext` provides `private`, `tv.services` and `all`. `com.webos.service.tv.xpa` and `com.webos.service.tv.program` exist but the page gives no roles | same page | not tried on the C4 |
| Dev mode apps get their permission files from `/var/luna-service2-dev`, store apps from `/var/luna-service2` | same page | not tried on the C4 |
| The LG developer FAQ has no entry on tuner, broadcast, DVB or DRM access for apps | [webOS TV developer FAQ](https://webostv.developer.lge.com/faq) | read, no answer |
| A rooted TV app that wants live TV uses an IPTV playlist (M3U, HLS, Xtream), and says outright that it does not use LG's tuner | [CleanYourTV for LG webOS](https://github.com/lasharor/cleanyourtv-WebOS) | read, matches the other findings |
| The video path of a native app is NDL, which takes elementary streams, not a tuner handle | [webos.md](webos.md), measured on the C4 | measured on the C4 |

What the research found: no public document describes a way for a third party or native dev mode app to receive the TV's tuner as a stream, a file descriptor or a channel list. No community project was found that does it. The tuner output goes from the demodulator to the system decoder inside the TV, so a native app would at best be able to ask the system Live TV app to tune and show a channel on the TV's own plane, not to hand tvbench the transport stream. Whether the broadcast stream is DRM or kernel locked was not found in any source: not tried.

Verdict for now: the built-in tuner is not usable by tvbench as a source on any evidence found. It stays unverified until the read only probes below are run.

## Probes not yet run

The TV did not answer a ping when this was written, so no probe was run. All are reads, over the root shell of `scripts/webos-facts.sh`. None may tune, change a channel or change a setting.

| Question | Command | Run |
|---|---|---|
| Which luna services exist | `ls /usr/share/luna-service2/*.d /var/luna-service2*` and `ls-monitor -l` | not run |
| Which tv services and roles | `grep -rl 'com.webos.service.tv' /usr/share/luna-service2` then read the role files | not run |
| DVB driver nodes | `ls /dev/dvb* /dev/lg*` and `cat /proc/devices` | not run |
| Tuner types and region the model reports | `luna-send -n 1 -f luna://com.webos.service.config/getConfigs '{"configNames":["tv.model.*"]}'` (read only) | not run |
| Whether a native app's jail identity can reach a service | `luna-send-pub -n 1 -f luna://com.webos.service.tv.program/...` with a LIST or INFO style method only, from an app jail | not run |

If a public method answers, the next step is a design for a `webos-tuner` provider: what it returns, what the demuxer or NDL needs, the memory cost against the measured 300 MB free, and the user steps (dev mode, root). Without one, no design is written.

## Install and playback on the TV

Not done. It changes the TV and waits for the owner's go. The steps are `scripts/webos-build.sh`, `scripts/webos-install.sh 10.100.6.13 --dry-run`, the real install, a launch, reading `webos.log`, every remote key, one free channel and one radio channel from the box, the info panel, `/proc/meminfo` before and after, and `scripts/webos-remove.sh`. The box rules in the minisatip notes apply: one tune at a time, no reconfiguration, never while someone is watching.
