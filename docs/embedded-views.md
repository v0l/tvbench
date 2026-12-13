# Embedded views

Research of 13 Dec 2026 on showing third party web content inside tvbench, and what to do about DRM services. Facts and sources only. The one generic part belongs in glass_bench, not in tvbench.

## What exists today

| Where | What | Why it is not enough |
|---|---|---|
| glass_bench `render/src/renderer.rs` | `VideoLayer` trait (`draw(pass, width, height)`), `Renderer::set_video`, a transparent clear colour when a video layer is set | One layer, no rect keys, no ids, no output of input or clip areas, no focus. It is a draw hook, not an embedded view |
| tvbench `tv-app/src/video_hole.rs` | `HoleLayer` implements `VideoLayer`: a full screen triangle with a scissor rect and a blend of REPLACE writing transparent black, the same idea as egui's clear. `HoleHandle` carries one `Option<Rect>` | tvbench private, one rect, video only. This is the code to move into glass_bench_render and generalise |
| tvbench webOS path | The NDL exported window under the UI, the UI keeps a transparent hole ([webos.md](webos.md)) | A hardware plane for one video, not a native view |
| tvbench `kms_scanout.rs` | One primary plane per CRTC, a dumb or dma-buf framebuffer, atomic commit ([display.md](display.md)) | Overlay planes exist on vc4 but nothing uses them for a second client |
| hwmedia, lumina-video | Decoders, presented output, frame queues. No hole, no layer concept beyond the video texture | Not their job |
| tvbench `launch_app.rs`, `apps.toml` | Starts a kiosk browser (Cog) with a private profile and waits for it ([apps.md](apps.md)) | The launch half already exists. It has no handover of the display on KMS and no webOS launch |

No second copy of the hole may be written. The part is the existing `HoleLayer` moved into glass_bench_render, made keyed by rect.

## egui 0.38 EmbeddedView (read in the 0.38.0 sources)

- `egui/src/embedded_view.rs`: `EmbeddedView::new(id)` is a widget that allocates a rect and senses click and drag (so it takes keyboard focus like any widget), or `show_in(ui, rect)` for a rect that already exists. Placement is `Below` (default) or `Above`.
- Below: the widget adds `Shape::Clear(rect)` to the painter, clipped to the Ui clip rect. egui-wgpu `renderer.rs` handles `Primitive::Clear(rect)` by setting the scissor rect to the clip and rect intersection and drawing `clear.wgsl`: one full screen triangle whose fragment returns `vec4(0.0)`. Pipeline blend is replace. This is the same as tvbench `HoleLayer`.
- Output: `PlatformOutput::embedded_views` lists per view: `id`, `side`, `z_index` (the layer position in paint order), `rect`, `visible` (rect intersect clip, rounded to pixels), `egui_paint_areas` (rects of areas in layers in front: windows, popups, tooltips) and `egui_input_areas` (interact rects of widgets in front layers, such as a modal backdrop).
- Helpers: `view_input_areas()` is `visible` minus `egui_input_areas`: where the pointer goes to the view (Below). `view_paint_areas()` is `visible` minus `egui_paint_areas`: the mask for a view Above. `view_input_and_paint_areas()` for a platform that clips both with one shape (Win32 window region, CSS `clip-path`).
- The doc comment says Below needs a transparent surface, and on Windows only wgpu on DX12 gives one. Above loses shadows and backdrops of popups.
- egui does not see input that the platform delivers to the view.

## egui_webview (rerun-io/egui_crates, README read on 13 Dec 2026, work in progress)

| Platform | Backend | Placement | Notes |
|---|---|---|---|
| Web | iframe | below the canvas | |
| macOS | `WKWebView` through wry | below the surface | needs eframe's wgpu renderer |
| Linux, Windows | Chromium through CEF, off screen into an egui texture | in egui | works with every renderer, needs the `cef` feature, and `cef-download` fetches the binaries |

Facts read in the source (cloned 13 Dec 2026, paths under `crates/egui_webview/src`):

- `wry_page.rs` line 104 to 106: the system webview is created with wry `build_as_child(parent)`. The wry dependencies in `Cargo.toml` are under `cfg(target_os = "macos")` and `cfg(target_os = "linux")` tables; the README lists macOS only for the system webview.
- `macos.rs` 353 to 371: the child is placed by setting the frame of a `ClipView` to `output.visible` scaled by the zoom, and the `WKWebView` sits inside it.
- `macos/clip_view.rs`: `ClipView` clips the `WKWebView` to the visible area and keeps `egui_input_areas` for hit testing. Clicks inside those areas pass through to winit, the rest go to the page. If `view_input_areas()` is empty the whole view is one input area.
- `macos.rs` 355 to 365: when `output.view_input_areas()` is empty it uses a single full-size rect instead of the many in `egui_input_areas`.
- `chromium/handlers/render.rs` 74 and `chromium/layer.rs` 40: CEF `on_paint` gives a pixel buffer and dirty rects, and `Layer::paint` uploads them to an egui texture.
- `chromium/input.rs`: egui pointer, wheel and key events are replayed to CEF as `MouseEvent` and `KeyEvent` through `BrowserHost` (`replay` line 156, `pointer_moved` 222, `button_pressed` 239, `wheel` 273, `forward_keyboard_event` 336, with a click counter at 301). So CEF input is forwarded by egui and no native child exists.
- `chromium/install/download.rs` line 14: the CEF download comes from `cef-builds.spotifycdn.com`, only when the app calls `cef_install` with the `cef-download` feature.
- Windows has no system webview in this crate: it uses CEF. A WebView2 child is not implemented there.

`window.open` is reported as an event, not opened. Tab and Shift-Tab move focus between egui widgets and page elements.

## Per platform options

| Platform | Option | Facts |
|---|---|---|
| Linux, X11 | wry `build_as_child` (WebKitGTK) | wry README: child webviews are supported on macOS, Windows and Linux X11 only |
| Linux, Wayland | wry | README: `HasWindowHandle` builds cover Linux X11 only. Wayland needs `build_gtk` on a GTK container, which needs a GTK window, and tvbench uses winit and wgpu, so there is no container to give it. A child under a wgpu surface is not possible this way |
| Linux, any | CEF off screen (texture) | Works under winit and wgpu with no window child. CEF is a C++ dependency, not our code. It is BSD licensed, Chromium inside it is a mix of permissive licences. Measured on 13 Dec 2026 from `https://cef-builds.spotifycdn.com/index.json`, the minimal distribution of CEF 158.0.7 (the version `re_cef` 0.1.0+158.0.7 pins in egui_crates) is 339,832,832 bytes (324 MB) compressed for linux64 and 181,219,954 bytes (173 MB) for windows64, before unpacking. That is far over the 40 MB size limits in [art-size.md](art-size.md), so it could only be an optional download, never in the image |
| Linux, any | Separate browser process in its own window or subsurface | Needs a compositor. Cog on WPE already works as a full screen handover ([apps.md](apps.md)) |
| Windows | WebView2 child window or visual (wry) | Edge Chromium runtime, on Windows 10 and 11. Below needs wgpu on DX12 |
| macOS | `WKWebView` subview (wry) | Below the surface, used by egui_webview |
| Pi 5, direct KMS | No window system | The launcher owns the primary plane through atomic commits on card1. A second process cannot own a plane while the launcher holds DRM master. The realistic route is a fullscreen handover: the launcher drops master, the browser (Cog with its DRM or wayland-less backend, or a small compositor started only for it) takes the display, and the launcher takes it back on exit. A resident Wayland compositor is not wanted (cage was dropped) |
| webOS | Not embeddable | The web runtime is a separate process of the system. The route is the application manager: `luna-send -n 1 luna://com.webos.applicationManager/launch '{"id":"<app id>"}'`. [webos.md](webos.md) records that Netflix is a native app on the C4 (`appinfo.json` type native, main `bin/netflix.bin`) and YouTube is native (`cobalt`) |
| iOS, Android | `WKWebView`, `android.webkit.WebView` as native views | Both are the platform's own views and are placed by the app. Not run |

The Netflix app id on the C4 was to be read with `listApps` under the TV lease. The lease was taken on 13 Dec 2026 and the TV did not answer: ping to 10.100.6.13 lost 100 percent, and ports 9922 and 23 timed out. Nothing was launched. Command for later, with the lease held:

```sh
tv-lock run -- ssh lgtv4 "luna-send -n 1 -f luna://com.webos.applicationManager/listApps '{}'" | grep -o '"id":"[^"]*"' | grep -i netflix
```

## DRM matrix

Search results read on 13 Dec 2026, not measured by us. Nothing here was played.

| Platform | Module | Cap stated by sources |
|---|---|---|
| Chrome and Firefox on Linux and macOS | Widevine L3 (software CDM) | Netflix up to 1080p there, Disney+ 720p in any desktop browser ([forasoft](https://www.forasoft.com/learn/video-streaming/articles-streaming/widevine-l1-l2-l3)) |
| Desktop browsers in general | L3 | 720p or lower on most services, 1080p and 4K need L1 ([hedgevpn](https://hedgevpn.com/en/blog/drm-widevine-playback/)) |
| Edge on Windows | PlayReady (hardware) or Widevine | A user report: with PlayReady off, Netflix drops to 720p ([Microsoft Q and A](https://learn.microsoft.com/en-us/answers/questions/2383299/playready-drm-and-widevine-drm-conflict-on-edge-at)) |
| Apple | FairPlay in WebKit | Only in Apple's WebKit builds. WebKitGTK and WPE have no FairPlay |
| Stock CEF, WebKitGTK, WPE on Linux | none shipped | Widevine is a closed module that Google licenses. Stock CEF builds do not include it. We ship none, so these services do not start |
| Pi 5 | none | No hardware secure path, so at best L3 if a module could be installed, which the project does not do |
| webOS | the TV's own app | The installed Netflix app plays with the TV's DRM, which is the only HD route |

What this host can check without playing anything (13 Dec 2026):

- `ls /usr/lib/libwidevinecdm.so ~/.mozilla/firefox/*/gmp-widevinecdm`: no such file. Only Google Chrome has one, `/opt/google/chrome/WidevineCdm/_platform_specific/linux_x64/libwidevinecdm.so`, which is not our stack.
- `grep -rniE "widevine|wpe|cog" buildroot dist targets.toml scripts docs/debian-os.md`: no match, so no image config lists a Widevine module, WPE or Cog. `command -v cog WebKitWebProcess` printed nothing, so Cog is not installed here either.
- WebKitGTK 4.1 on this host, loaded through its Python binding in a headless sway with a page that calls `navigator.requestMediaKeySystemAccess` for `com.widevine.alpha`, `org.w3.clearkey` and `com.microsoft.playready`: `hasRMKSA=undefined` and all three `TypeError`. This WebKitGTK build exposes no EME at all, not even ClearKey. wry on Linux uses the same engine.

The measured result for tvbench today is: nothing DRM protected plays in an embedded or kiosk browser. This matches [apps.md](apps.md).

## Recommendation

1. Embed only non DRM pages: a phone remote page, settings pages, local web apps, open sites. Do not promise HD playback of any DRM service.
2. Launch DRM services: on webOS start the TV's installed app through the application manager, on Linux boxes hand the display to a kiosk browser and take it back on exit.
3. One generic glass_bench part, `EmbeddedView`, in three pieces:
   - render: `HoleLayer` moved from tvbench into glass_bench_render, taking a list of keyed rects per frame instead of one, with the scissor helper and a headless test of the pixels cleared.
   - ui: a per frame output list (`id`, `rect`, `visible`, `input_areas`, `paint_areas`, `z`) built from the rects of layers in front, with the subtract helpers egui has, and a focus region so Back leaves the view.
   - platform: a trait `NativeView` (`place(visible, input_areas)`, `hide`, `load(url)`, `focus`, `release_focus`) with implementations per platform behind features: wry on Windows, macOS and X11, none on Wayland and KMS.
4. The spike was not built. On Wayland wry has no child view for a winit window, CEF is 200 MB or more and off screen (so no hole is needed), and the DRM question is settled without it. The part is cheap only for the render and ui pieces, and a hole with no native view behind it is already what the player does.

## Launcher tile for DRM services (design)

A Sources kind `app` in `apps.toml` next to `web` and `source`:

```toml
[[app]]
id = "netflix"
name = "Netflix"
kind = "app"
webos_id = "<id read from listApps>"
verdict = "partial"
note = "Opens the TV's own app. Back from the app returns here."
```

- Plan: `launch_app::plan` returns `Launch::System { id }` on webOS when the id is listed, `Launch::Blocked` elsewhere with the Widevine reason, and `Launch::Browser` for non DRM web kinds as today.
- webOS: a `luna-send` call to `applicationManager/launch` with the id. The launcher saves its state first and is relaunched by the user's Home or Back, because the TV keeps the app resident.
- Linux KMS: the launcher releases DRM master, starts the kiosk process, waits for it to exit, takes master back and redraws the last screen. A test uses a fake launcher and a fake display owner.
- The catalogue parser keeps refusing piracy ids, and `widevine = true` entries stay unreplaceable on boxes with no module.
