# Art size

Every picture is decoded at a size taken from where it is drawn, not from a constant.

## Backdrops (Home hero, Details, screensaver)

The texture width is the window width in physical pixels, rounded up to the next bucket in `BUCKETS` (256, 384, 512, 768, 1280, 1920, 2560, 3840), then capped by three limits. Height follows at 16 by 9, or the source's own aspect when the image is decoded by width only.

| Limit | Where it comes from |
|---|---|
| The source image width | Jellyfin reports `Width` per image, kept in `Image::size`. Art is never upscaled. |
| The GPU's largest texture | `wgpu::Limits::max_texture_dimension_2d` from the device the `Stage` was built on. |
| The memory budget | One eighth of `MemAvailable` from `/proc/meminfo`, shared by two live backdrop groups (the current hero and the next). On the webos feature `MemAvailable` is clamped to 300 MB, the figure recorded in [webos.md](webos.md). A group is the full texture plus the 512 wide placeholder, each counted with its mip chain (4/3 of the base). |

Worked out: on a desktop with 8 GB free the budget is 1 GB and a 3840 wide hero (33 MB, 44 MB with mips) fits. On the TV the budget is 37.5 MB, so the width falls to 1280. The Pi 5 (direct-drm) reads its own `MemAvailable` the same way. Hardware results are in [status.md](status.md).

The Jellyfin request carries the same width as `maxWidth`, with `quality` left to the server default. The disk cache key includes the requested size, so a 4K variant is never served to a 720p window.

## Posters and stills

The drawn width in physical pixels (card width times the layout scale) rounded up to a bucket, capped by the GPU's largest texture. Posters are 2 by 3, stills 16 by 9. The Jellyfin request uses the texture size as `maxWidth` and `maxHeight`.

## Decoding

The one time downscale runs on the image thread with Lanczos3. A source smaller than the target stays at its size and is drawn with linear filtering. Textures are created with mipmaps, so a hero shown in a small window does not shimmer.

## Placeholder and swap

The 512 wide version is requested first and shown at once. The full size version replaces it in place when it arrives and fades in over 0.28 s (instant with reduced motion), at the same aspect, so nothing moves. Textures of a changed hero are removed the next frame, and uploads are limited to about one 1080p frame of pixels per frame.

## Tests

`tests/hero_art.rs` covers the size table, the Jellyfin URL width, the source cap, the per platform budget and a decode time for a 4K image. `tests/hero_textures.rs` covers the placeholder swap, the bounded texture count over 20 hero changes, the byte budget and the frame gap while a 4K image decodes. `TVBENCH_STILLS_DIR=dir cargo test -p tv-app --test hero_stills` writes the stills at 1280x720, 1920x1080, 3840x2160 and 390x844 from generated 1080p and 2160p sources.
