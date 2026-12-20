#![cfg(feature = "os")]

use tv_app::splash::{
    FbBits, FbInfo, Observation, describe, plan, rasterise, repaint_reason, write_frame,
};

fn rgb565(width: usize, height: usize, stride_bytes: usize) -> FbInfo {
    FbInfo {
        width,
        height,
        stride_bytes,
        bits: FbBits {
            bits_per_pixel: 16,
            red: (11, 5),
            green: (5, 6),
            blue: (0, 5),
        },
    }
}

fn xrgb8888(width: usize, height: usize) -> FbInfo {
    FbInfo {
        width,
        height,
        stride_bytes: width * 4,
        bits: FbBits {
            bits_per_pixel: 32,
            red: (16, 8),
            green: (8, 8),
            blue: (0, 8),
        },
    }
}

fn pixel(info: &FbInfo, bytes_per_pixel: usize, frame: &[u8], x: usize, y: usize) -> u32 {
    let at = y * info.stride_bytes + x * bytes_per_pixel;
    let mut v = [0u8; 4];
    v[..bytes_per_pixel].copy_from_slice(&frame[at..at + bytes_per_pixel]);
    u32::from_le_bytes(v)
}

#[test]
fn sixteen_bit_five_six_five_is_planned_with_two_bytes_a_pixel() {
    let info = rgb565(64, 32, 64 * 2);
    let p = plan(info).unwrap();
    assert_eq!(p.bytes_per_pixel, 2);
    assert_eq!(p.stride_px, 64);
    assert_eq!(p.frame_bytes, 64 * 2 * 32);
}

#[test]
fn thirty_two_bit_xrgb_is_planned_with_four_bytes_a_pixel() {
    let info = xrgb8888(64, 32);
    let p = plan(info).unwrap();
    assert_eq!(p.bytes_per_pixel, 4);
    assert_eq!(
        p.format.unpack(p.format.pack(0x12, 0x34, 0x56)),
        (0x12, 0x34, 0x56)
    );
}

#[test]
fn a_grayscale_framebuffer_is_refused_naming_the_bits() {
    let info = FbInfo {
        width: 64,
        height: 32,
        stride_bytes: 64,
        bits: FbBits {
            bits_per_pixel: 8,
            red: (0, 0),
            green: (0, 0),
            blue: (0, 0),
        },
    };
    let err = plan(info).unwrap_err();
    assert!(err.contains("red has length 0"), "{err}");
    assert!(describe(&info).contains("8 bpp"));
    assert!(describe(&info).contains("refused"));
}

#[test]
fn a_stride_shorter_than_a_row_is_refused_with_both_numbers() {
    let info = rgb565(64, 32, 64);
    let err = plan(info).unwrap_err();
    assert!(err.contains("stride 64"), "{err}");
    assert!(err.contains("128 bytes"), "{err}");
}

#[test]
fn overlapping_colour_masks_are_refused() {
    let info = FbInfo {
        width: 8,
        height: 8,
        stride_bytes: 32,
        bits: FbBits {
            bits_per_pixel: 32,
            red: (8, 8),
            green: (8, 8),
            blue: (0, 8),
        },
    };
    let err = plan(info).unwrap_err();
    assert!(err.contains("overlap"), "{err}");
}

#[test]
fn the_splash_paints_dark_corners_a_blue_band_and_a_light_wordmark() {
    let w = 160;
    let h = 90;
    let soft = rasterise(w, h);
    let rgba = soft.rgba();
    let at = |x: usize, y: usize| {
        let s = (y * w + x) * 4;
        (rgba[s], rgba[s + 1], rgba[s + 2])
    };
    let corner = at(0, 0);
    assert!(
        corner.0 < 60 && corner.2 < 90,
        "corner {corner:?} is not dark"
    );
    let band_y =
        (h as f32 * 0.5 + h as f32 * (200.0 / 1080.0) * 0.62 + h as f32 * 0.06 * 0.5) as usize;
    let band = at(w / 2, band_y);
    assert!(
        band.2 > band.0 + 40,
        "band at {band_y} is {band:?}, not the accent blue"
    );
    let mut light = 0;
    for y in 0..h {
        for x in 0..w {
            let p = at(x, y);
            if p.0 > 200 && p.1 > 200 && p.2 > 200 {
                light += 1;
            }
        }
    }
    assert!(
        light > 40,
        "only {light} light pixels, the wordmark did not draw"
    );
}

#[test]
fn writing_a_sixteen_bit_frame_leaves_no_zero_pixels_and_honours_the_stride() {
    let info = rgb565(32, 18, 32 * 2 + 8);
    let soft = rasterise(32, 18);
    let mut frame = vec![0u8; info.stride_bytes * info.height];
    let p = write_frame(&soft, &info, &mut frame).unwrap();
    assert_eq!(p.bytes_per_pixel, 2);
    assert_eq!(p.stride_px, 36);
    assert_ne!(pixel(&info, 2, &frame, 0, 0), 0);
    for y in 0..info.height {
        let row = &frame[y * info.stride_bytes..y * info.stride_bytes + 32 * 2];
        assert!(row.iter().any(|b| *b != 0), "row {y} is blank");
        let pad = &frame[y * info.stride_bytes + 32 * 2..(y + 1) * info.stride_bytes];
        assert!(
            pad.iter().all(|b| *b == 0),
            "padding of row {y} was written"
        );
    }
}

#[test]
fn a_short_buffer_or_a_size_mismatch_is_refused() {
    let info = rgb565(16, 9, 32);
    let soft = rasterise(16, 9);
    let mut short = vec![0u8; info.stride_bytes * info.height - 1];
    let err = write_frame(&soft, &info, &mut short).unwrap_err();
    assert!(err.contains("needs"), "{err}");
    let other = rgb565(32, 9, 64);
    let mut frame = vec![0u8; other.stride_bytes * other.height];
    let err = write_frame(&soft, &other, &mut frame).unwrap_err();
    assert!(err.contains("16x9"), "{err}");
    assert!(err.contains("32x9"), "{err}");
}

fn seen(info: FbInfo, id: &str, graphics: Result<bool, String>) -> Observation {
    Observation {
        fb: Ok((info, id.to_string())),
        console_graphics: graphics,
    }
}

#[test]
fn an_unchanged_screen_is_not_repainted() {
    let info = xrgb8888(64, 32);
    let id = "simpledrmdrmfb";
    assert_eq!(repaint_reason(&info, id, &seen(info, id, Ok(true))), None);
}

#[test]
fn every_way_the_screen_can_be_taken_from_the_splash_asks_for_a_repaint() {
    let info = xrgb8888(64, 32);
    let id = "simpledrmdrmfb";
    let cases: Vec<(&str, Observation)> = vec![
        ("driver changed", seen(info, "vc4drmfb", Ok(true))),
        ("mode changed", seen(xrgb8888(128, 64), id, Ok(true))),
        ("text mode", seen(info, id, Ok(false))),
        ("tty hung up", seen(info, id, Err("EIO".into()))),
        (
            "fb unreadable",
            Observation {
                fb: Err("ENODEV".into()),
                console_graphics: Ok(true),
            },
        ),
    ];
    for (name, observation) in cases {
        let why = repaint_reason(&info, id, &observation);
        assert!(why.is_some_and(|w| !w.is_empty()), "{name} must repaint");
    }
}

#[cfg(target_os = "linux")]
mod device_wait {
    use tv_app::splash::{show, wait_for_device};

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("splash-wait-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn waits_for_framebuffer_that_appears_late() {
        let d = tmp("late");
        let fb = d.join("fb0");
        let marker = d.join("first-frame");
        let later = fb.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            std::fs::write(later, b"").unwrap();
        });
        assert!(wait_for_device(
            fb.to_str().unwrap(),
            marker.to_str().unwrap()
        ));
        t.join().unwrap();
    }

    #[test]
    fn marker_before_framebuffer_exits_cleanly_without_painting() {
        let d = tmp("marker");
        let fb = d.join("fb0");
        let marker = d.join("first-frame");
        std::fs::write(&marker, b"").unwrap();
        let out = show(
            fb.to_str().unwrap(),
            d.join("tty").to_str().unwrap(),
            marker.to_str().unwrap(),
        )
        .unwrap();
        assert!(out.contains("nothing painted"), "{out}");
    }
}
