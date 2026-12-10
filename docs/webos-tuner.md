# webOS tuner

Whether tvbench on an LG C4 (OLED65C44LA, webOS 11.2.0) can play live TV from a SAT>IP box, and whether it can use the TV's own tuner. Hardware state is in [status.md](status.md), the app design in [webos.md](webos.md) and [webos-play.md](webos-play.md), the tuner provider in [live-tv.md](live-tv.md).

## Question A: live TV from the SAT>IP box

The `sat` tuner provider is compiled into every build and talks plain HTTP to the box, so it needs nothing from the TV's own tuner. The path on the TV is the same as any other stream: the provider gives an MPEG-TS stream, the demuxer splits it, and the NDL path presents it. Status: see the install section at the end.

## Question B: the TV's own tuner

### Public sources

| Claim | Source | State |
|---|---|---|
| Live TV on webOS TV is a system app driven by system luna services, not an API of the app SDK | [Luna Service API introduction](https://webostv.developer.lge.com/develop/references/luna-service-introduction) lists the supported luna APIs for apps; the only TV one is TV Device Information | confirmed on the C4, see the probes |
| A non system app can only call luna endpoints marked `public`, or endpoints of its own service. Root `luna-send` can call private ones, `luna-send-pub` only public ones | [webosbrew, Luna service bus](https://www.webosbrew.org/pages/luna-service-bus.html) | confirmed on the C4, see the probes |
| The TV services the community has dumped are private | same page | confirmed on the C4, see the probes |
| The LG developer FAQ has no entry on tuner, broadcast, DVB or DRM access for apps | [webOS TV developer FAQ](https://webostv.developer.lge.com/faq) | read, no answer |
| A rooted TV live TV app uses an IPTV playlist and says outright that it does not use LG's tuner | [CleanYourTV for LG webOS](https://github.com/lasharor/cleanyourtv-WebOS) | read |
| The video path of a native app is NDL, which takes elementary streams, not a tuner handle | [webos.md](webos.md) | measured on the C4 |

### Probes on the C4

All reads, over the Homebrew Channel root shell on port 23 (the same one `scripts/webos-facts.sh` uses). Nothing was tuned, no channel was changed, no setting was written. The foreground app at the time was `org.jellyfin.webos`, from `luna-send -n 1 -f luna://com.webos.applicationManager/getForegroundAppInfo '{}'`.

| Question | Command | Answer |
|---|---|---|
| DVB nodes | `ls -l /dev/dvb/adapter0`, `grep -E "dvb\|vdec" /proc/devices` | `/dev/dvb/adapter0` has `demux0` to `demux3`, `dvr0` to `dvr3`, `ca0` to `ca3`, `delivery0` to `delivery3`, `acas0` and `frontend0`, all mode 600 root. Character major 212 `DVB`, 161 `vdec`. Also `/dev/lg/aad0 acap0 aclk0 adbg0 adec0 aenc0 ...`, `/dev/lgdrv`, `/dev/lgib`, `/dev/lgsnap` |
| Tuner services | `ls /usr/share/luna-service2/services.d` filtered | `com.webos.service.legacybroadcast-dvb`, `legacybroadcast-atsc`, `broadcastconfigd`, `broadcast-channel-mixer`, `broadcast-conf-downloader`, `broadcast-systemui-manager`, `iepg`, `epgdb`, `lgchannelurl`, `livepickplus`, `hybridtvmanager`, `hybridtvapiserver`, `hbbtv.serviceendpoints`, `tvrm`, `tvpower`, `utp-dvb` and others. There is no `com.webos.service.tv.channel` |
| Who may call the DVB service | `roles.d/com.webos.service.legacybroadcast-dvb.role.json`, `api-permissions.d/com.webos.service.legacybroadcast-dvb.api.json` | The service is `/usr/sbin/legacy-broadcast-dvb`, names `com.webos.service.legacybroadcast.*` (`channel`, `broadcast`, `scan`, `dvr`, `frontend`, `videosink`, `cas`, `program` and more). Its 61 KB api file has two groups only: `private` and `legacybroadcast.service` |
| Other tuner services | api files of `broadcastconfigd`, `iepg`, `broadcast-channel-mixer`, `lgchannelurl` | `broadcastconfigd` and `iepg`: `private` only. `broadcast-channel-mixer`: group `broadcastchannelmixer`. `lgchannelurl` (a URL list service for LG Channels, not the tuner): groups `private`, `all` and internal ones |
| Model | `luna://com.webos.service.config/getConfigs '{"configNames":["tv.model.*"]}'` | `toolType` C4, `supportDvrReady` true, `supportCiAp` true (CI slot), `supportTvLink` true. No tuner type key in `tv.model.*` |
| A public identity, channel list | `luna-send-pub -n 1 -f luna://com.webos.service.tv.channel/getChannelList '{}'` | `Service does not exist` |
| A public identity, legacy broadcast | `luna-send-pub ... luna://com.webos.service.legacybroadcast.channel/getChannelGroupList`, `.../legacybroadcast.broadcast/getCurrentChannel`, `.../legacybroadcast.channel/getChannelListUpdateStatus` | each: `Denied method call ... for category "/"` |
| A public identity, LG channel URL | `luna-send-pub ... luna://com.webos.service.lgchannelurl/getMediaUrlList '{}'` | `Denied method call` |

`luna-send-pub` is the best stand in for a jailed app identity. A dev mode app gets the groups in `/var/luna-service2-dev/client-permissions.d` (the Homebrew Channel lists many, none for broadcast in the part read). The probe was run as root with the public only tool, not from inside a tvbench jail, so a jailed identity was not tested directly.

### Conclusion

No callable public interface for the built-in tuner was found. The DVB service answers only the `private` and `legacybroadcast.service` groups, the channel list and current channel methods are denied to a public caller, and the device nodes are root only. A native tvbench app cannot ask for the channel list, the current channel or the transport stream. As root, `luna-send` can reach private methods, but that would tune the TV the user is watching and was not done, and it still would not hand over a stream: the output goes from the demodulator to the system decoder.

Verdict: tvbench cannot use the TV's built-in tuner as a source. No `webos-tuner` provider is designed, because there is no interface to design it against. The route for live TV on the TV is the SAT>IP box (question A) or any IP source. Using the DVB nodes directly as root would need exclusive use of `frontend0` and `demux0` against the system app, and was not tried: DRM and kernel locks on the broadcast path were not examined.

## Install and playback on the TV

The first real run of tvbench on the C4. The ipk built with `scripts/webos-build.sh` (release, armv7, 52 s, 25 MB binary, newest glibc symbol 2.39, check ok) and packed with `scripts/webos-package.sh` (15 MB ipk) installed with `scripts/webos-install.sh 10.100.6.13` and showed in `listApps`. The user was watching `org.jellyfin.webos`, MemAvailable 436404 kB.

| Step | Result |
|---|---|
| Launch with `luna://com.webos.applicationManager/launch` | `sam` logged `NL_APP_LAUNCH_BEGIN` and made the jail, but no tvbench process stayed up and the foreground app stayed Jellyfin. No `webos.log` appeared in the app config directory |
| Run the binary by hand from the root shell with `XDG_RUNTIME_DIR=/tmp/xdg WAYLAND_DISPLAY=wayland-0` and a private `TVBENCH_CONFIG_DIR` | The dynamic loader resolved every library. The log says `webos window 1920x1080 modes [(1920, 1080)]`, so SDL opened a window and the mode list came back. Then `webos window failed: no adapter`, exit code 1: `No suitable graphics adapter found ... gl not compatible with provided surface` |
| Second message | `Invalid appId specified OR Unsupported Application Type: (null)` from the SDL luna bridge, expected for a process not started by `sam` |

So the window and the SDL load work on the C4, and the wgpu GLES path does not yet find an adapter that fits the surface made from the SDL window. Nothing after that point ran: no first frame, no key was received, no SAT>IP source was added, no channel or radio service was played and the minisatip box was never tuned (it was idle, one ssh client, no stream). Decoder path, frame rate, render time per frame and the memory with the app running were not measured. Every key row stays unrecorded.

The app was removed with `scripts/webos-remove.sh` and `listApps` no longer lists it. The jail directory, the app folder and the temporary files are gone. The TV settings, inputs and other apps were not touched, and no key was injected.

### Second run: GL fixed

The adapter was rejected because the Mali EGL has no config with `EGL_NATIVE_RENDERABLE` (36 configs, all 0), so wgpu 30 marked the window surface not presentable. `eglCreateWindowSurface` itself works on the `wl_egl_window` with the plain window config and with an ES3 RGBA8888 config, through `eglGetDisplay`, `eglGetPlatformDisplayEXT` and `eglGetPlatformDisplay` alike. `crates/tv-app/examples/webos_egl_probe.rs` prints this. The fix is a patched copy of wgpu-hal in `vendor/wgpu-hal` (workspace `[patch.crates-io]`) that accepts the window tier as presentable on 32 bit ARM Linux and asks for an 8 bit per channel config.

| Check | Result |
|---|---|
| First frame | Mali-G52, GL, Fifo, 1920x1080, formats Rgba8UnormSrgb to Rgba16Float |
| Frame cost | 3 to 5 ms render per frame, about 25 frames per second on the UI, 93 to 105 MB resident, MemAvailable 465 to 540 MB, stable for over 20 minutes |
| Config directory | the app home is read only, so the config directory is now `/media/developer/tvbench/config`, where `webos.log` appears |
| Keys | SDL key events carry the scancode at byte 20 and the repeat flag at byte 17. Arrows 82, 81, 80, 79, Enter 40, Back 482 (mapped to Escape), cursor shown 484, hidden 485, pointer and wheel all arrive and work. Play, Pause, colour keys, channel keys and digits were not pressed |
| SAT>IP | the in app autoplay hook found the 545 service book and tuned BBC One NE HD, then failed with `cannot reach the server: timeout: connect`: the TV network has no route to the box on 8875. No stream, no decoder path, no radio service, no frame rate of video |

The autoplay hook exists only in the webos build and only runs when `autoplay.txt` is in the config directory, one line per service as `seconds name`. The app was removed with `scripts/webos-remove.sh` and `listApps` no longer lists it, the jail and data directory are gone.
