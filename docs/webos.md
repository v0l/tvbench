# webOS

How tvbench could run as a native app on an LG webOS TV, from what was read on an LG OLED65C44LA (C4, webOS 11.2.0). Nothing of tvbench has run on a TV. The only things done on the TV were read only shell commands, listed below. Hardware state is in [status.md](status.md).

## Facts read from the TV

Shell: the Homebrew Channel root telnet on port 23. `scripts/webos-facts.sh` repeats the main reads.

| Question | Command | Answer |
|---|---|---|
| Kernel | `uname -a` | `6.12.44-352 aarch64`, 4 cores, Cortex-A76 class (`CPU part 0xd0b`) |
| Userland | `od -An -tx1 -N20 /lib/libc.so.6` | `7f 45 4c 46 01 01 01 03 ... 03 00 28 00`: ELF class 32, machine 0x28 (ARM). Every app and library checked is 32 bit: `/bin/busybox`, `libmali.so`, `libNDL_directmedia.so`, `ld-linux.so.3`, the Netflix binary, and `/proc/PID/exe` of the compositor and audiod |
| 64 bit loader | `ls -la /lib/ld-linux-aarch64.so.1` | a dangling link to `../lib64/...`; `/usr/lib64` holds 19 files and only a plain 64 bit libc, no GPU or Wayland libraries. A 64 bit app has no graphics stack to link |
| ABI | `od -An -tx1 -j36 -N4 libmali.so` | `00 02 00 05`: EABI5 with the soft float flag. Rust target `armv7-unknown-linux-gnueabi` |
| libc | `/lib/libc.so.6` | glibc 2.39 on the C4 (webOS 11), glibc 2.31 on the 43UQ75006LF (webOS 7.5). `libstdc++.so.6.0.32` is present on the C4 |
| OS | `luna-send ... osInfo/query` | webOS TV 11.2.0, core 11.2.0-3713, firmware 43.22.04, model `OLED65C44LA.DEKQLJP` |
| Memory | `/proc/meminfo` | MemTotal 2018540 kB, MemAvailable about 300 MB with Netflix, YouTube, Disney+, the browser and live TV resident, CmaTotal 692224 kB, CmaFree 4 MB |
| Storage | `df -h` | `/var` 966 MB overlay, `/tmp` 986 MB tmpfs, `/media` 6 GB ext4 (`/dev/mmcblk0p59`, 3.9 GB free), root squashfs read only |
| Compositor | `ps` | `surface-manager --socket=wayland-0` (a Weston 10 style compositor with the `webos-shell-starfish.so` shell). Socket `/tmp/xdg/wayland-0`, mode `srw-rw----` owner root group `composit`. There is no `/run/user` |
| Wayland globals | `XDG_RUNTIME_DIR=/tmp/xdg WAYLAND_DISPLAY=wayland-0 weston-info` | `wl_compositor` 4, `wl_subcompositor`, `wp_viewporter`, `wp_presentation`, `zwp_linux_dmabuf_v1` 3, `wl_drm` 2, `mali_buffer_sharing` 5, `weston_direct_display_v1`, `wl_shm`, two `wl_output`, `wl_webos_shell` 2, `wl_shell` 1, `wl_webos_input_manager`, `wl_webos_foreign`, `wl_webos_surface_group_compositor`, `wl_starfish_pointer`, `wl_starfish_output`, three `wl_seat` (`default`, `rcu_seat`, `mrcu_seat`). There is no `xdg_wm_base` and no `zxdg_decoration` |
| Output modes | same | 1920x1080, 3840x2160 and 1280x720, all 60.000 Hz. `/sys/class/graphics/fb0/virtual_size` reads `1920,2160` |
| GPU | `ls /usr/lib`, `strings libmali.so` | Arm Mali, driver `libmali.so.0.46.0`, `/dev/mali0` is mode 666. Reports OpenGL ES 3.2 and GLSL ES 3.20. `libEGL.so.1.4.0`, `libGLESv2.so.2`, `libgbm.so.1`, `libwayland-egl.so.1`. EGL client extensions `EGL_KHR_platform_wayland`, `EGL_EXT_platform_wayland`, `EGL_KHR_platform_gbm`, `EGL_EXT_platform_base`, plus `EGL_WL_bind_wayland_display` |
| Vulkan | `ls /usr/share/vulkan/icd.d`, `strings libmali.so` | an ICD file `mali.json` (api 1.3.216) points at `libmali.so`, but the library holds no `vk*` symbol (count 0). There is no `libvulkan.so`. Vulkan is not usable |
| /dev/dri | `ls -l /dev/dri` | `card0` and `renderD128` are mode 600 root only. `/dev/fb0` is group `composit`. A normal app does not open DRM, it is a Wayland client |
| Input | `/proc/bus/input/devices` | `LGE RCU`, `LGE M-RCU - Builtin` (js0 to js2), `LGE W-RCU`, `LGE Simple Premium`, `IoT keypad`, all `event*` nodes group `composit`. Apps get them through the three Wayland seats, not the nodes |
| Audio | `/proc/asound/cards`, `ps` | ALSA cards `lg115x` and `LGSIC`, `audiod` and a system wide `pulseaudio` (user `pulse`, socket `/var/run/pulse/native`). `libasound.so.2` and `libpulse.so.0` are on the TV |
| Video | `ls /usr/lib` | `libNDL_directmedia.so.1`, `libNDL_media.so.1`, `libNDL_vt.so.1`, `libNDL_esplayer_impl`, `libSDL2-2.0.so.0` (2.0.14, the SDL-webOS fork), `libwayland-webos-client.so.1`, GStreamer 1.24 libraries. The kernel stateful decoder is `/dev/video21` (see hwmedia) |
| Native apps | `grep '"type"' appinfo.json` | 18 system apps and Netflix are `"type": "native"`; Netflix has `"main": "bin/netflix.bin"` and `"cloudgame_active": true`. YouTube is native with `"main": "cobalt"`, the Home screen is `"type": "flutter"`. The Homebrew Channel is a web app plus a service |
| Launch of a dev app | `/proc/PID/exe` | `/var/palm/jail/netflix/media/cryptofs/apps/usr/palm/applications/netflix/bin/netflix.bin`, owner uid 5326 group `jailer`: `sam` starts an app inside a jail |
| Dev apps | `ls /media/developer` | `apps`, `jail_app.conf`, `log`, `temp`, `tmp`. Installed ipks live under `/media/cryptofs/apps/usr/palm/applications/<id>` (16 there today) |
| Limits | `ulimit -a` | 524288 open files, 8 MB stack, memory not capped per process. The kill policy is in `sam` and `wam` config, not read |

Notes from the table. The hwmedia run log says the same about the userland, so the facts agree: the kernel is 64 bit and the whole userland is 32 bit soft float. The Mali library has the GLES entry points only. The compositor does not offer `xdg_shell`, so a stock `winit` Wayland window cannot be made: `winit` 0.30 needs `xdg_wm_base`.

## Packaging paths

Sources: [webosbrew native app guide](https://www.webosbrew.org/develop/guides/native-app), [workflow](https://www.webosbrew.org/develop/guides/workflow), [environment setup](https://www.webosbrew.org/develop/guides/env-setup), [Wayland notes](https://www.webosbrew.org/develop/guides/wayland), [remote keys](https://www.webosbrew.org/develop/guides/native/remote), [media APIs](https://www.webosbrew.org/develop/guides/native/media), [appinfo.json](https://www.webosbrew.org/develop/guides/appinfo), [template-native-gui-app](https://github.com/webosbrew/template-native-gui-app), [native-toolchain](https://github.com/webosbrew/native-toolchain), [SDL-webOS](https://github.com/webosbrew/SDL-webOS), [SS4S](https://github.com/mariotaku/ss4s), [moonlight-tv](https://github.com/mariotaku/moonlight-tv), [wayland-protocols](https://github.com/webosbrew/wayland-protocols), [ares-cli-rs](https://github.com/webosbrew/ares-cli-rs).

| Path | What it is | Verdict |
|---|---|---|
| A. Native ipk | `appinfo.json` with `"type": "native"` and `"main"` the binary, packed by `ares-package`, started by `sam`. The binary links the TV's own `libSDL2`, `libwayland-*`, `libEGL`, `libGLESv2`, `libNDL_directmedia` and bundles the rest | Implement this |
| B. Web shell plus native service | An HTML app (Chromium) draws the UI, a native `luna` service does the work | Rejected: the home screen would be Chromium, not the wgpu renderer, and video would sit behind the web video element. A second UI is the thing tvbench avoids |
| C. `libwebos_*` and playerAPIs | Same binary as A, using more TV libraries | Not a separate path: it is a choice inside A. The `libwebos_*` files on this TV are crypto and HAL helpers, not a UI or media API |

Why A. A process only gets a window if `sam` launches it with its app id, the shell registration and `XDG_RUNTIME_DIR=/tmp/xdg` (hwmedia found a telnet launched process crashes in `wl_webos_shell_get_shell_surface`). Only a native ipk gets that. It is also the route moonlight-tv uses, with an SDL window, NDL for video and the TV libraries at run time. The native type draws on its own Wayland surface, so the hardware video plane under it stays reachable (the NDL exported window), which a web app cannot do for our renderer. Keys arrive through the compositor as keyboard and pointer events.

The ipk has `appinfo.json` (`id`, `version`, `vendor`, `type`, `main`, `title`, `icon`, `largeIcon`, `splashBackground`, optional `cloudgame_active` and `noSplashOnLaunch`) and the binary. It installs with `ares-install` or the Homebrew Channel on a rooted TV. A stock TV installs only LG signed apps, so Developer Mode or root stays a user step.

## Chosen design

1. Build target `armv7-unknown-linux-gnueabi`, soft float, glibc 2.31 on the oldest supported TV (webOS 7.5), 2.39 on the C4. Link with the webosbrew `arm-webos-linux-gnueabi_sdk-buildroot` toolchain so the glibc symbol versions are not newer than the TV. The Debian `gcc-arm-linux-gnueabi` linker works for hwmedia's 462 KB test program, the same is the first try for tvbench.
2. Window and input: a `webos` backend of `tv-app` that does not use winit. It loads the TV's `libSDL2-2.0.so.0` with `dlopen` (as hwmedia does), creates one fullscreen window, and turns SDL events into the events the app already takes (`tv-core` input). Reasons: no `xdg_shell` on the TV, the webOS shell calls are in the TV's SDL, and the opcode of `wl_webos_shell` requests changes between releases ([Wayland notes](https://www.webosbrew.org/develop/guides/wayland)), which SDL-webOS handles.
3. Rendering: `wgpu` with only the `gles` feature on this target (no `vulkan`), a surface from the SDL window's `wl_display` and `wl_surface`, the GLES 3.2 context from the Mali EGL.
4. Video: first the hwmedia NDL backend with `PresentTarget::Layer` on the exported window of the SDL window (the TV scales and shows the picture under the UI, and the UI keeps a transparent hole). Fallback, needing no app id: the V4L2 stateful decoder into NV12 frames uploaded as textures.
5. Audio: lumina's FFmpeg decoder writes 48 kHz stereo PCM to lumina's audio output, cpal's PulseAudio host on the TV's system socket, with cpal's ALSA host as the fallback, see [webos-play.md](webos-play.md). Not yet confirmed audible on the C4. Passthrough comes from the NDL audio path (hwmedia D21, audio presented), not from PCM.
6. Data: state in `/media/developer/tvbench` (dev apps) or the jail's own data directory, config in a writable folder chosen at start, never a system partition.

## Hard questions

| Question | State | Evidence or the experiment |
|---|---|---|
| Does the TV give wgpu a Vulkan surface | no | `libmali` has 0 `vk` symbols, no `libvulkan.so`. wgpu must use GLES |
| Does the Mali accept wgpu's GLES backend | unknown | The driver reports OpenGL ES 3.2, wgpu needs 3.0 for its shaders. Experiment: `ep1` below |
| Can a native app open 3840x2160 at 60 Hz | unknown | The compositor lists the 3840x2160 mode at 60.000 Hz, the framebuffer reports `1920,2160`. Experiment: `ep2` |
| Can the UI draw at 3840x2160 within 2 GB | unknown | MemAvailable is about 300 MB with other apps resident. A 4K RGBA target is 33 MB, double buffered 66 MB. Experiment: `ep2` reads the memory use. The renderer already has a lower render scale |
| Video on the TV plane | unknown | hwmedia: NDL opens inside an app, `NDL_DirectMediaLoad` still segfaults. Experiment: `ep3` |
| V4L2 into a texture | partly | decode to NV12 verified bit exact on this TV by hwmedia without a window. The upload and copy cost at 4K is unmeasured |
| Audio passthrough | unknown | not tested. NDL takes PCM and Opus on webOS 5 and up per SS4S, AC3 only on webOS 4. Atmos over eARC through a third party app is not documented. Experiment: `ep4` |
| Remote keys | partly | webosbrew documents arrows and OK as keyboard keys and the Magic Remote as a pointer, with Back, Exit, Home and colour keys behind an access policy that is off unless the app asks. Three seats exist on this TV (`default`, `rcu_seat`, `mrcu_seat`), so every `wl_seat` must be bound. Not tried by tvbench |
| Lifecycle | unknown | Not read: the `sam` and `wam` memory policy. Netflix and YouTube are resident now, so the TV keeps several apps. Plan: save state on every screen change to the data directory and relaunch into it |

Experiments, each a small file for the supervisor to approve, run as the installed app and all removable (`ares-install -r`):

1. `ep1`: a native test ipk (`org.tvbench.glprobe`) that dlopens SDL, makes a window, makes a wgpu GLES device, clears the screen blue, and logs adapter info, limits, EGL extensions and frame times for 300 frames.
2. `ep2`: the same at 1280x720, 1920x1080 and 3840x2160, logs `refresh`, frame time p50 and p99 and `MemAvailable` before and after.
3. `ep3`: hwmedia `tv_check` as the installed app with `HWMEDIA_TV_STEP` set to `window`, then `video`, with the SDL window and a transparent hole.
4. `ep4`: hwmedia `tv_check` audio step, then the PulseAudio route, then NDL direct audio with an AC3 sample.

Each needs the TV's Developer Mode or a root `ares-install`, which the TV owner must allow. None was run.

## Cross build

`scripts/build webos` builds `tv-app` for `armv7-unknown-linux-gnueabi` with `--no-default-features --features webos`, strips it, packages it with lumina's FFmpeg build in `lib/`, and fails when:

- a needed library is neither in `scripts/webos-tv-libs.txt` (the libraries read from the TV) nor one of the FFmpeg libraries the ipk carries,
- a glibc symbol is newer than 2.31 (`max_glibc` in `targets.toml`),
- the binary is over `max_mb`,
- `libavcodec` or `libavformat` does not report LGPL 2.1 or later (`no-gpl`).

The linker is the Debian `arm-linux-gnueabi-gcc`. The `webos` entry of `targets.toml` names `sysroot = "armel"` (Debian bullseye armel from archive.debian.org, glibc 2.31, `libasound2-dev`, `libc6-dev`, `libgcc-s1`, unpacked by `scripts/make-sysroot.sh` without root) for the ALSA headers cpal's ALSA host builds against, and `ffmpeg = "webos"`: the build runs lumina's `scripts/build-ffmpeg.sh` with `FFMPEG_TARGET_OS=webos` from the pinned lumina checkout once (40 s with 3 jobs), keeps the prefix under the target root keyed by the script's hash, and sets `FFMPEG_DIR` and the runpath `$ORIGIN/lib`. `LUMINA_SRC` points it at another lumina checkout. The newest glibc symbol in the binary and in the FFmpeg libraries is 2.38. CI runs the same entry point on every push in the `webos-cross` job and keeps `dist/webos` as an artifact.

The `webos` feature leaves out `winit`, `arboard` and the GPU and hwmedia parts of lumina, and turns on `wgpu/gles`, the hwmedia `webos` backend, and lumina-video-core with `ffmpeg`. The glass_bench_render crate still enables the Vulkan backend of wgpu, which loads `libvulkan` at run time and finds none on the TV, so wgpu falls to GLES; dropping it needs a feature on glass_bench_render. The CUDA, NVDEC, VA-API and Vulkan Video backends of hwmedia are not compiled. The default `desktop` feature keeps today's build.

Built result on the Debian host: the binary is 27.8 MB stripped (27.4 MB with the app side demuxers and decoders it replaced) and needs `libavcodec.so.61`, `libavformat.so.61`, `libavutil.so.59`, `libswresample.so.5` from its own `lib/`, `libasound.so.2` from the TV, and `libc.so.6`, `libm.so.6`, `libgcc_s.so.1` and the loader `ld-linux.so.3`. The FFmpeg libraries add 3.9 MB. The installed app is 33.0 MB, the ipk 17.1 MB. The TV libraries (SDL, EGL, GLES, Wayland, NDL) are loaded with `dlopen`, so they never appear in the needed list.

Size budget, from the TV: `/media`, where installed apps and the app's data dir live, has 3.9 GB free. The updater (`tv-update::webos`) keeps `new.ipk`, `installed.ipk` and `previous.ipk` in `/media/developer/tvbench/update` for the way back, and the installer unpacks the new version next to the running one, so the worst moment of an update holds 3 ipks and 2 installed copies on `/media`. The budget gives an update at most 5 percent of the free space, 195 MB. An installed copy is the binary plus 5.3 MB of FFmpeg, licence and icons, and an ipk is about 0.55 of the installed size (gzip), so 3 x 0.55 x installed + 2 x installed <= 195 MB gives an installed size up to 53 MB and a binary up to 48 MB. `max_mb` is 48 and `WEBOS_MAX_IPK_MB` is 30. RAM does not bound it: the download is streamed to disk, and the app's own run time memory is measured on the TV (first run step 3). Today: binary 27.8 MB, installed 33.0 MB, ipk 17.1 MB, 117 MB at the worst moment of an update.

Native dependencies for the target: `drm-sys` and `wayland-sys` load their libraries at run time or are unused, `alsa-sys` (through cpal) links `libasound.so.2`, `ffmpeg-sys-next` links the bundled FFmpeg, and there is no sqlite in the workspace.

Player. The webOS build plays through `PresentedPlayer` on lumina's FFmpeg demuxer, audio decoder and audio output, with the picture on the TV's own decoder (see webos-play.md). The audio and subtitle policy modules are copied under `src/media_policy` for the build without lumina and stay the lumina ones on desktop.

## Window, graphics and input backend

Code: `crates/tv-app/src/webos_window.rs` (the SDL loop, only built with `webos`), `webos_host.rs` (window plan, SDL event decoding, lifecycle, all testable) and `webos_input.rs` (the key table). Window, graphics and input on the TV are UNTRIED until the first run below.

- The window loads `libSDL2-2.0.so.0` with `dlopen`, opens one fullscreen window, reads `wl_display` and `wl_surface` with `SDL_GetWindowWMInfo` and makes a wgpu surface on the GL backend only. Surface formats and present modes are printed and logged, Fifo is used when offered.
- Size: 1920x1080 when the output lists it. `TVBENCH_WEBOS_SIZE=3840x2160` asks for another listed mode, an unlisted one falls back with a note. 4K stays off until the memory experiment `ep2` is done. The layout scales from the 1080 design height, so 1080p and 4K give the same layout and overscan is 0 by default.
- Render runs on the frame pump thread, the SDL loop only polls events and paints.
- Lifecycle: SDL background saves state and pauses painting, foreground resumes, quit, terminating and the Exit key save state and close.
- Keys use scancodes from SDL-webOS `SDL_scancode.h`. None is recorded from the TV yet, every row in `webos_input::TABLE` has `recorded: false`. Back and Exit are only delivered when the access policy hints are set, the window sets `SDL_WEBOS_ACCESS_POLICY_KEYS_BACK` and `_EXIT`. Home stays with the TV. Colour keys are only logged for now. Media keys drive the player, channel keys zap live TV, number keys type digits, the cursor hide key clears the pointer. Magic Remote motion, buttons and wheel become the pointer events the app already handles.
- The hint bar shows OK and Back instead of Enter and Esc.

First launch (needs the user's go, installed app started by `sam`, not from a telnet shell):

```
ares-launch org.tvbench.app
```

Read `logs/tvbench.log` in the app's config directory (`TVBENCH_CONFIG_DIR`, else `$HOME/.config/tvbench`, see [logging.md](logging.md)): the window size and modes, the adapter name and backend, the surface formats and present modes, `first frame presented`, and any `render:` line. Press each remote key and compare with the table.

## Package

`scripts/webos-package.sh` (run by `scripts/build webos`) takes the stripped binary and writes `dist/webos/org.tvbench.app_<version>_arm.ipk`. `ares-package` is not installed on the build host, so the script builds the ipk by hand: an `ar` archive of `debian-binary` (`2.0`), `control.tar.gz` and `data.tar.gz`, with fixed owner and time so the result is repeatable. If `ares-package` is on the path the script also runs `ares-package --info` on the result.

Layout of `data.tar.gz`, all under `usr/palm/applications/org.tvbench.app/`:

| File | Content |
|---|---|
| `appinfo.json` | `id org.tvbench.app`, `version` from the workspace, `vendor tvbench`, `type native`, `main tvbench`, `title`, `icon`, `largeIcon`, `splashBackground` |
| `tvbench` | the stripped 32 bit ARM binary, mode 0755 |
| `icon.png`, `largeIcon.png`, `splash.png` | 80x80, 130x130 and 1920x1080, rendered by the `webos_icons` example of `tv-app` (the app's own renderer and bold wordmark on the dark brand gradient, run headless on the software Vulkan driver by `scripts/webos-icons.sh`) |
| `lib/libavcodec.so.61`, `libavformat.so.61`, `libavutil.so.59`, `libswresample.so.5`, `libswscale.so.8` | lumina's LGPL FFmpeg build for the TV, stripped, found through the binary's runpath `$ORIGIN/lib`; a user can replace them with their own build of the same major versions |
| `COPYING.LGPLv2.1`, `THIRD_PARTY_LICENSES` | the LGPL text and lumina's notice with the FFmpeg version, source URL and configure line (`write-third-party-licenses.sh`) |

No `requiredPermissions` are set: the spike found none needed for a window. Fonts and shaders are compiled into the binary. The script fails if the binary is not ARM, a file is over 48 MB (`WEBOS_MAX_FILE_MB`) or the ipk is over 30 MB (`WEBOS_MAX_IPK_MB`), see the size budget under Cross build.

`scripts/test-webos-package.sh` unpacks the ipk and checks the members, the appinfo fields, id and type, that the version equals the workspace version, that every file the manifest names exists, that the main file is an executable ELF32 ARM, the icon sizes, the file size limit, that no secret patterns appear, and that only the app dir is written. It also runs both scripts in dry run. It needs no TV and builds a tiny ARM stub when `WEBOS_BIN` is not set.

On every push and pull request the `webos-cross` job in the CI workflow runs the same steps as the release workflow through the shared action `.github/actions/webos-package`: `scripts/build webos` (cross build, package, checks), and `scripts/test-webos-package.sh`. Each run uploads `dist/webos/*` as the `tvbench-webos` artifact, kept for 14 days, and writes the ipk size and sha256 into the job summary. Download the `tvbench-webos` artifact from a run and install the ipk in it with `scripts/webos-install.sh <tv-address> --ipk <file>`.

## Install and remove

Both scripts need the TV address as an argument and never assume one. Each prints every command before it runs, and `--dry-run` prints the plan and touches nothing.

```
scripts/build webos
scripts/webos-install.sh <tv-address> --dry-run
scripts/webos-install.sh <tv-address>
scripts/webos-remove.sh <tv-address> --dry-run
scripts/webos-remove.sh <tv-address>
```

Routes, chosen with `--route`:

| Route | How |
|---|---|
| `telnet` (default) | The Homebrew Channel root shell on port 23. The desktop serves the ipk with a short lived `python3 -m http.server`, the TV fetches it with `wget` into `/tmp`, then `luna-send` calls `com.webos.appInstallService/dev/install` |
| `ssh` | The Developer Mode jail on port 9922 (`prisoner`, key from `WEBOS_SSH_KEY`, default `~/.ssh/lgtv4_webos_rsa`). The ipk is streamed into `/tmp` and installed with the same luna call |

After the install the script reads `luna://com.webos.applicationManager/listApps` and fails unless `org.tvbench.app` is listed. It then deletes the copied ipk. The remove script calls `appInstallService/dev/remove` for the app id, deletes `/media/developer/tvbench` and any copied ipk in `/tmp`, and checks the app is gone from the list. It refuses a data dir outside `/media/developer`. The `appInstallService/dev/install` call is known to work on this TV: the hwmedia test app was installed through it on the C4. Whether this ipk installs is not known. Neither script touches a system partition or a TV setting.

First run: open the launcher and pick tvbench. Until the window backend is tried on the TV the app may exit at start, so read `logs/tvbench.log` as described under Window, graphics and input backend. If the install call reports an error, read `/media/developer/log` on the TV before trying again. The ssh route needs Developer Mode switched on and its session extended.

The play path (presented NDL video first, V4L2 frames as the fallback) is in [webos-play.md](webos-play.md).

## Release and update

Install from a release: download `tvbench-<tag>-webos-armv7.ipk`, check it against `SHA256SUMS`, then `scripts/webos-install.sh <tv-address> --ipk <file>`. Updates, the Homebrew Channel manifest `webosbrew.json` and how to submit it are in [release.md](release.md). None of it has run on a TV.

## Checked on the TV and not

| Item | State |
|---|---|
| 32 bit soft float userland, glibc 2.39 (C4) or 2.31 (43UQ75006LF), 4 cores | read |
| Wayland socket and globals | read |
| GLES 3.2 string in `libmali`, no Vulkan symbols | read from the library file, no context made |
| 3840x2160 at 60 Hz offered by the compositor | read |
| Input device and seat list | read |
| Audio cards and sound server | read |
| hwmedia V4L2 decode and NDL probe | from the hwmedia run log, not rerun here |
| ipk built from the real cross build (17.1 MB with lumina's FFmpeg in `lib/`), members, appinfo, icons, ELF arch, size and version checked by `scripts/test-webos-package.sh` | done, no TV |
| Install and remove scripts in dry run | done, no TV |
| Install, appears in the launcher list, launch, remove | done on the C4, the process stays up under sam |
| Window, GLES context, frame times | done on the C4: Mali-G52, GL, Fifo, 1920x1080, about 25 fps, 3 to 5 ms render |
| Remote keys | Up, Down, Left, Right, Enter, Back (as Escape), cursor shown and hidden, pointer and wheel recorded and working. Play, Pause, colour keys, channel keys and digits not recorded |
| Video plane, passthrough | not tried |
| Presented video through the TV decoder, audio through lumina's FFmpeg decoder and cpal | written and tested with the fake backend and lumina's FFmpeg on the build host, not tried on the TV (see webos-play.md) |

## Follow up steps

1. Cross build: done, see Cross build. Check `webosbrew-toolbox-ipk-verify` against firmware 11 with the ipk step.
2. Packager and appinfo: done, see Package, with lumina's LGPL FFmpeg in `lib/`.
3. Window and input backend: `tv-app` `webos` module on the TV's SDL, one fullscreen window sized from the output (1920x1080 first, 3840x2160 after `ep2`), key map (arrows, Enter, Back with the access policy hint, colour keys), pointer events for the Magic Remote, all three seats. Layout tests stay in process with synthetic events.
4. Video: the presented layer player on lumina's FFmpeg demuxer is written and wired in `webos_window.rs`, see webos-play.md. Still to do: a surface alpha mode that shows the plane, and the V4L2 NM12 fallback.
5. Audio: lumina's decoded PCM through cpal's PulseAudio host first, heard on the TV, then the NDL path and AC3 and EAC3 passthrough checks per [audio.md](audio.md). Atmos stays not claimed until heard through eARC.
6. Install and update: done, see Release and update.
7. CI: a job that installs the webosbrew SDK archive, builds the ipk and runs `ipk-verify`, uploading the ipk as an artifact. No TV in CI.
8. Release workflow: done, see Release and update.
