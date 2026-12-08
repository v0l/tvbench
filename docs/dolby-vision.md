# Dolby Vision

Status: nothing here is verified on a TV. Every profile below is marked not verified on hardware until a user reports the file and the TV. Everything is checked in software only (lavapipe, CPU references, RPUs generated with the `dolby_vision` crate).

tvbench never outputs Dolby Vision. It reads the Dolby Vision metadata and plays the file through the HDR10 or SDR paths in [hdr.md](hdr.md), either from the base layer or from the base layer mapped with the RPU.

## Profiles and what a library holds

Jellyfin reports `DvProfile`, `DvLevel`, `DvBlCompatibilityId` and `VideoRangeType` per video stream. `tv_core::dovi::DoviInfo` keeps the three numbers and `DoviInfo::path` picks the path.

| Profile | Base layer | In a typical library | Jellyfin range type | Path | Details badge | Hardware |
|---|---|---|---|---|---|---|
| 8.1 | HDR10 (PQ, BT.2020) | streaming rips, most files | `DOVIWithHDR10` | base layer as HDR10, RPU ignored | Dolby Vision (plays as HDR10) | not verified on hardware |
| 8.4 | HLG | phone and camera clips, rare | `DOVIWithHLG` | base layer as HLG, RPU ignored | Dolby Vision (plays as HLG) | not verified on hardware |
| 7 MEL or FEL | HDR10 (dual layer, enhancement layer in a second stream) | UHD disc rips | `DOVIWithEL`, `DOVIWithHDR10` | base layer as HDR10, enhancement layer ignored | Dolby Vision (plays as HDR10) | not verified on hardware |
| 5 | IPTPQc2, no fallback | some streaming rips | `DOVI` | RPU reshaping and IPT to RGB in the shader | Dolby Vision (mapped by tvbench) | not verified on hardware |
| 8.2 | SDR | rare | `DOVIWithSDR` | RPU mapping, same shader as profile 5 | Dolby Vision (mapped by tvbench) | not verified on hardware |

Profile 7 plays as its HDR10 base layer. With a MEL the base layer is the whole picture. With a FEL the enhancement layer adds detail to the shadows and highlights, which tvbench does not decode (it needs a second HEVC decoder on a second stream and the NLQ composition). A FEL file therefore plays at the quality of its base layer. Jellyfin usually hands out the base layer only when it remuxes, which is the same outcome.

Profile 8.1 files with an RPU that differs from the HDR10 base layer (shot by shot brightness trims) lose those trims. HDR10 tone mapping uses the mastering display and content light numbers instead.

## What a Pi 5 can do

The Pi 5 has no Dolby Vision hardware path and no licence. The HEVC decode is V4L2 stateless or software. The RPU travels in the bitstream as HEVC NAL unit type 62 (unspecified 62), so it is readable without a Dolby component.

- `crates/tv-render/src/dovi.rs` finds NAL 62 units (`find_rpu_nals`), parses one with the `dolby_vision` crate (`DoviParams::from_nal`) and keeps the reshaping curves, the YCC to RGB matrix and offset, the RGB to LMS matrix and the source luminance.
- The shader (`dovi_common.wgsl`) applies the reshaping per component (polynomial and MMR pieces, up to 8 pieces, order 3 MMR), subtracts the offset, applies the matrix, decodes PQ to LMS nits, and converts LMS to BT.2020 RGB with the fixed Dolby matrix times the RPU RGB to LMS matrix. The result goes through the same BT.2390 tone map as HDR10 and then to the SDR or the HDR target.
- The RPU is read once at the start of playback (the first frame that carries one) and applied to every frame. Per frame RPU updates and the display management trims (L1 to L8 metadata) are not applied.
- The dolby_vision crate panics on one coding (linear interpolation pieces). `from_nal` catches it and the file then plays as if no RPU were found.

Not done: FEL decode, per frame RPU upload, L2 and later trims, profile 4 and 10 testing, and any non 4:2:0 10 bit base layer.

## Real Dolby Vision output

Not possible with this image, and the sources say why.

Real Dolby Vision to a TV needs either the standard (TV led) mode or low latency (player led, LLDV) mode. Both need the HDMI source to send a Dolby Vision vendor specific infoframe (VSIF, IEEE OUI 0x00D046) and, for TV led, to put the Dolby tunnelled RGB or YCbCr 4:2:2 12 bit signal on the link with the RPU inside the pixel data. The TV has to be a Dolby licensed display chain, and the source needs a Dolby licence and certification to use the name and the signalling.

What the vc4 driver in the Raspberry Pi 6.12 tree does (read from `drivers/gpu/drm/vc4/vc4_hdmi.c` and `drivers/gpu/drm/display/drm_hdmi_state_helper.c`):

- `vc4_hdmi_write_infoframe` writes whatever infoframe the DRM core hands it, into the HDMI packet RAM. The driver itself builds none.
- The DRM HDMI state helper generates exactly four infoframes: AVI, SPD, the HDR DRM infoframe (`hdr_drm`, from `HDR_OUTPUT_METADATA`) and the HDMI forum vendor infoframe (`hdmi_generate_hdmi_vendor_infoframe`, only for 4K and 3D mode signalling). There is no property, ioctl or hook to send a Dolby VSIF.
- The vc4 HDMI colour paths are RGB, YCbCr 4:4:4, 4:2:2 (12 bit container) and 4:2:0. No Dolby tunnelled mode.

So even with the RPU embedded in pixels by the player, the box could not announce Dolby Vision, and a TV would show the tunnelled picture as garbage or ignore it. To change that needs a kernel patch to send an arbitrary vendor infoframe, a licence from Dolby for the source side, and a TV to test on. None of that is in scope. The finding stands until the vc4 sources change.

## Licences and the Dolby name

| Component | Licence | Use |
|---|---|---|
| `dolby_vision` crate 3.4.0 (quietvoid) | MIT | RPU parsing, linked into `tv-render` |
| `dolby_vision` dependencies (anyhow, bitvec, bitvec_helpers, crc, tinyvec) | MIT or Apache-2.0 | transitive, see `Cargo.lock` |
| libplacebo (`colorspace.c`, `pl_dovi` code) | LGPL-2.1-or-later | read only for the published constants and the order of operations. No code or binary is used. |
| dovi_tool | MIT | not used |

The libplacebo source is the reference for the Dolby LMS to RGB matrix and the reshaping order. The matrix values are numbers from a standard, and the WGSL and Rust here are written for this project. The LGPL code is not copied, so the image licence is not affected.

Trademark: the words Dolby Vision are used in the UI as a label of what the source file is (the Details badge). tvbench shows no Dolby Vision logo, never writes "Dolby Vision certified" or "supports Dolby Vision output", and the badge text always says how the file plays ("plays as HDR10", "mapped by tvbench"). `tv_core::dovi` has a test that fails if a badge claims certification.

## Test data

No Dolby test content is in the repo. The tests generate RPUs with `GenerateConfig` from the `dolby_vision` crate (profile 5, 8.1 and 8.4), write them to NAL bytes and parse those back. `crates/tv-render/tests/dovi.rs` checks the parse, corrupt input, the polynomial and MMR maths and the NAL scanner. `crates/tv-render/tests/dovi_gpu.rs` renders a synthetic profile 5 bar frame on lavapipe, compares the GPU to the CPU reference, and compares both with the intended colours.

`crates/tv-app/tests/dovi_player.rs` makes its own HEVC stream at test time: ffmpeg (run as a tool) encodes 12 frames of one flat colour with x265, and the test splices a generated profile 5 or 8.1 RPU NAL after every picture. Nothing is stored in the repo and no Dolby content is involved. The tests run `probe_rpu` on it and assert the profile, run the player on it and compare the mapped centre pixel with the CPU reference (within 6 codes), and compare it with the same file played as plain HDR10. These tests skip unless the first Vulkan adapter is llvmpipe, so run them with `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json` on a machine with a real GPU.

Stills: ![Profile 5 frame without and with the RPU](media/dolby-vision-p5-before-after.png) is a synthetic profile 5 bar frame read as plain BT.709 YCbCr (left, the purple and green picture a player gets without the RPU) and after the RPU mapping (right).

## What to send to check a profile on a TV

1. The file name, the Jellyfin `DvProfile`, `DvLevel`, `DvBlCompatibilityId` and `VideoRangeType`.
2. The TV model and whether its info screen reports HDR10, HLG or SDR while the file plays.
3. A photo of the TV and the Details badge. It is then recorded in `docs/status.md`.
