# Display path on split GPUs

The Pi 5 has two DRM devices. `card0` is `v3d`, which renders and has no connectors. `card1` is `vc4-drm`, which owns the HDMI connectors, the CRTCs and the planes. wgpu's direct surface (VK_EXT_acquire_drm_display) needs one Vulkan device that also owns the display, so it cannot work here. The launcher renders offscreen and scans out itself.

## Card discovery

`display_card.rs` reads `/sys/class/drm`. It picks the first card with a connected connector, else the first card with any connector, else the only card. `TVBENCH_DRM_CARD` overrides it. The choice and the reason are logged as `display card <path>: <reason>`. A card with no connectors is never opened for display.

## Present path

1. wgpu renders the frame into an offscreen texture on the V3D device.
2. The frame is copied to a mapped buffer and then into one of two dumb buffers on the display card.
3. The first frame is an atomic commit with a mode set: connector CRTC_ID, CRTC ACTIVE and MODE_ID, primary plane CRTC_ID, SRC and CRTC rectangles and FB_ID.
4. Every later frame is a non blocking atomic commit that changes FB_ID and asks for a page flip event.
5. The next frame waits for that event on the DRM fd before writing into the buffer that just left the screen. The interval between events is the vsync pacing, logged every 300 frames. A missing event for 200 ms is an error, and so is a connector that is no longer connected. Both drop the link: the loop logs `display lost: <reason>`, waits for a stable connector and reopens it (see `link_watch.rs`) without ending the process.

HDR metadata and the 10 bit link stay on the connector properties in `drm_hdr.rs`. The readback path presents 8 bit only, so HDR output through it is not available yet.

## Zero copy on the Pi 5

Read from the Pi with `vulkaninfo` from the vulkan-tools package and the `readback_cost` example.

- V3DV (Mesa 26.2.8, Vulkan 1.3) exposes VK_EXT_external_memory_dma_buf, VK_KHR_external_memory_fd, VK_EXT_image_drm_format_modifier, VK_EXT_physical_device_drm, VK_EXT_queue_family_foreign and VK_KHR_external_semaphore_fd.
- For B8G8R8A8, A2B10G10R10 and A2R10G10B10 it lists two modifiers: linear (0x0) and 0x0700000000000006. Linear is renderable.
- The vc4 primary planes accept linear (0x0) for XR24, AR24, XB30, XR30 and more, and the Broadcom modifiers 0x07..01, 04, 03 and 05 only for the NV12 family. Modifier 0x07..06 is not listed by any plane.
- So the shared modifier is linear. `dmabuf.rs` creates the render images with the linear modifier and external memory, exports the dma-buf, and the scanout imports it on card1 with PRIME and AddFB2. Measured on the Pi 5 without a display: both images exported (pitch 10240, 14745664 bytes), both imported and framed on card1, and a hash of the dma-buf contents equals a hash of the rendered frame read back through wgpu. The commit and the IN_FENCE_FD are not tried because no output is connected, so the render is waited on with a GPU poll before each commit.
- The scanout uses this path when the export works and falls back to the dumb buffer readback when the extensions, the export or the import fail. The log says `scanout path: zero copy dma-buf, linear` or `scanout path: dumb buffer readback`.

## IN_FENCE_FD

Read on the Pi 5 with the `zero_copy_probe` example: every plane on card1, primary and overlay, has the `IN_FENCE_FD` property. The plan for the commit with a connected output:

1. Export the render fence as a sync file fd (VK_KHR_external_semaphore_fd, which V3DV exposes) and set it as `IN_FENCE_FD` on the primary plane in the same atomic commit as `FB_ID`. The kernel then waits for the render before scanning out, and the CPU wait on the GPU goes away.
2. When the plane has no `IN_FENCE_FD`, or the semaphore export fails, the commit keeps today's behaviour: wait for the GPU with a device poll, then commit. The log says which one ran.
3. Until a TV is connected the fence path is not run, so the poll path is the shipped one.

## Readback cost

Measured on the Pi 5 with no display, at 2560x1440 with the menus screen rendered offscreen on V3D:

| Stage | ms per frame |
|---|---|
| render and GPU wait | 48.9 |
| copy to a mapped buffer | 4.3 |
| memcpy into a dumb buffer on card1 | 9.7 |
| total | 62.9 |

The render alone is 49 ms, so the frame rate is GPU bound at about 20 fps, in line with the window path. Readback adds 14 ms, which costs 60 fps only if the render gets under 33 ms. The zero copy path measured the same 48.9 ms for render and wait with nothing added, so it saves the 14 ms.
