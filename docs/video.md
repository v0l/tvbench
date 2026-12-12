# Video: deinterlacing

Interlaced video (1080i and 576i satellite and terrestrial channels, DVD rips, TV captures) is detected from the stream and deinterlaced on the GPU at the field rate. Hardware results are in [status.md](status.md).

## Detection

`tv_core::scan` reads the first part of the video elementary stream (`tv-app/src/scan_probe.rs` pulls about 2.5 s of it from the url through a second FFmpeg demuxer) and gives `Interlace { None, TopFirst, BottomFirst, Mixed }`.

| Codec | What is read |
|---|---|
| H.264 | SPS `frame_mbs_only_flag`, `mb_adaptive_frame_field_flag`, VUI timing, `pic_struct_present_flag`; per picture `field_pic_flag` and `bottom_field_flag`; the picture timing SEI `pic_struct` for frames |
| MPEG-2 | sequence extension `progressive_sequence`; picture coding extension `picture_structure`, `top_field_first`, `progressive_frame` |

The decoder output caps (`interlace-mode`, `field-order`) are read as well. When the stream is flagged interlaced and the decoder says `progressive`, the decoder already deinterlaced and nothing is done twice (`effective_interlace`). Parser tests run over bytes recorded from a real 1080i H.264 service and a real 576i MPEG-2 service on 28.2E (heads of the elementary stream, no picture worth keeping), a bottom field first and a progressive H.264 stream.

## The filter

`tv-app/src/deinterlace.wgsl`, run by `deinterlace.rs`, is a motion adaptive filter written from the published idea of Yadif (Xinyu Li, Michael Niedermayer and others describe it as: for each missing line take the spatial interpolation between the lines above and below, pick the edge direction by the smallest difference, and clamp it to the range the temporal neighbours allow, which come from the previous, current and next frames). No code of yadif or bwdif was read or copied, both are GPL 2 or later, and the player is MIT and the FFmpeg build LGPL only. What is implemented:

1. The kept lines of the field come through unchanged.
2. A missing line is the average along the best of three directions (left, straight, right) of the lines above and below.
3. The result is clamped to the average of the same line in the frames before and after the missing field, widened by the largest temporal difference measured on the neighbouring lines. A static picture keeps all its detail, a moving edge cannot be pulled back to the old position.
4. Chroma (4:2:0, NV12 or planar) is deinterlaced the same way on its own half height grid, then luma and chroma are combined to RGB in a second pass with the BT.601 or BT.709 matrix chosen by frame height.

Bob (spatial only, no temporal pass) is the cheaper pass. Output is two pictures per frame, so 1080i25 plays at 50 pictures a second. The first field is shown when the frame arrives, the second after half the measured frame interval (`FieldClock`), each once.

## Settings

Settings, Deinterlacing: Off, Auto (default, only when the stream is flagged interlaced), Always. Deinterlacing quality: Automatic, Motion adaptive, Bob. Saved under the `deinterlace` setting in `config.db`. In Automatic the measured cost of the adaptive pass (a timed, synchronised run on the first six fields and every 30th frame) is compared with half the field interval; when it is over, bob is used and the adaptive pass is tried again after 150 fields. Nothing is a fixed guess.

The playback info panel shows `Scan` (`Interlaced, top field first, deinterlaced`, `Progressive`), `Deinterlacer` (method and cost) and `Playing at 50 fps (deinterlaced from 25i)`. The shown rate is counted from the fields actually presented over the last 2 seconds (`RateMeter`), the source rate from the frames; a progressive stream or Off reads the frame rate. `deinterlace::presented_rate` is the one place that picks between the two meters: the field rate when it is about twice the frame rate, otherwise the frame rate.

## Limits

Deinterlacing is skipped for HDR tone mapped and Dolby Vision frames and for RGB frames. One frame of latency is added (the next frame is needed). The pinned lumina-video path is used, see [player.md](player.md).

## Tests

`tv-app/tests/deinterlace_gpu.rs` on lavapipe: a bar moving 4 px per field, no combing, static card unchanged to within 1 level, field order, planar and NV12 agreeing, odd sizes down to 1x1, no read outside the textures (validation scope), and red proofs (without the temporal check the static lines soften, with the field order inverted the bar test fails, with no deinterlacing the bar combs). `tv-core` has the cost governor and field clock tests.
