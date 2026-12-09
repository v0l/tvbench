# Display path on split GPUs

The Pi 5 has two DRM devices. `card0` is `v3d`, which renders and has no connectors. `card1` is `vc4-drm`, which owns the HDMI connectors, the CRTCs and the planes. wgpu's direct surface (VK_EXT_acquire_drm_display) needs one Vulkan device that also owns the display, so it cannot work here. The launcher renders offscreen and scans out itself.

## Card discovery

`display_card.rs` reads `/sys/class/drm`. It picks the first card with a connected connector, else the first card with any connector, else the only card. `TVBENCH_DRM_CARD` overrides it. The choice and the reason are logged as `display card <path>: <reason>`. A card with no connectors is never opened for display.

## Present path

1. wgpu renders the frame into an offscreen texture on the V3D device.
2. The frame is copied to a mapped buffer and then into one of two dumb buffers on the display card.
3. The first frame is an atomic commit with a mode set: connector CRTC_ID, CRTC ACTIVE and MODE_ID, primary plane CRTC_ID, SRC and CRTC rectangles and FB_ID.
4. Every later frame is a non blocking atomic commit that changes FB_ID and asks for a page flip event.
5. The next frame waits for that event on the DRM fd before writing into the buffer that just left the screen. The interval between events is the vsync pacing, logged every 300 frames. A missing event for 200 ms is an error, and so is a connector that is no longer connected. Both end the direct path with `direct display failed at scanout: <reason>`.

HDR metadata and the 10 bit link stay on the connector properties in `drm_hdr.rs`. The readback path presents 8 bit only, so HDR output through it is not available yet.

## Zero copy on the Pi 5

Read from the Pi with `vulkaninfo` from the vulkan-tools package and the `readback_cost` example.

- V3DV (Mesa 26.2.8, Vulkan 1.3) exposes VK_EXT_external_memory_dma_buf, VK_KHR_external_memory_fd, VK_EXT_image_drm_format_modifier, VK_EXT_physical_device_drm, VK_EXT_queue_family_foreign and VK_KHR_external_semaphore_fd.
- For B8G8R8A8, A2B10G10R10 and A2R10G10B10 it lists two modifiers: linear (0x0) and 0x0700000000000006. Linear is renderable.
- The vc4 primary planes accept linear (0x0) for XR24, AR24, XB30, XR30 and more, and the Broadcom modifiers 0x07..01, 04, 03 and 05 only for the NV12 family. Modifier 0x07..06 is not listed by any plane.
- So the shared modifier is linear. A linear V3D image exported as a dma-buf can be imported on card1 with PRIME and scanned out, and no copy is needed. This is the design for the zero copy step. It is not built or run yet.

## Readback cost

Measured on the Pi 5 with no display, at 2560x1440 with the menus screen rendered offscreen on V3D:

| Stage | ms per frame |
|---|---|
| render and GPU wait | 48.9 |
| copy to a mapped buffer | 4.3 |
| memcpy into a dumb buffer on card1 | 9.7 |
| total | 62.9 |

The render alone is 49 ms, so the frame rate is GPU bound at about 20 fps, in line with the window path. Readback adds 14 ms, which costs 60 fps only if the render gets under 33 ms. The linear zero copy path removes the 14 ms.
