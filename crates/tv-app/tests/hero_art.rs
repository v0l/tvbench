use tv_app::art_size::{self, Limits, Role};
use tv_app::images::decode_and_fit;
use tv_app::textures::{sized_url, width_url};

const GPU_MAX_DIM: u32 = 8192;
const DESKTOP_MEM: u64 = 8 << 30;

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        image::Rgba([
            (x * 255 / w) as u8,
            (y * 255 / h) as u8,
            ((x / 8 + y / 8) % 2 * 255) as u8,
            255,
        ])
    });
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

#[test]
fn hero_width_follows_the_window_in_physical_pixels() {
    let l = Limits::new(GPU_MAX_DIM, DESKTOP_MEM);
    let table = [
        (1280, 1280),
        (1920, 1920),
        (3840, 3840),
        (390, 512),
        (1000, 1280),
        (5000, 3840),
    ];
    for (window, want) in table {
        assert_eq!(
            art_size::backdrop_width(window, None, &l),
            want,
            "window {window}"
        );
    }
}

#[test]
fn a_1920_source_in_a_1280_window_is_at_least_the_window_and_never_more_than_the_source() {
    let l = Limits::new(GPU_MAX_DIM, DESKTOP_MEM);
    let w = art_size::backdrop_width(1280, Some(1920), &l);
    assert!((1280..=1920).contains(&w));
    let w = art_size::backdrop_width(3840, Some(1920), &l);
    assert_eq!(w, 1920);
    let d = decode_and_fit(&png(1920, 1080), w, 0).unwrap();
    assert_eq!((d.w, d.h), (1920, 1080));
    let d = decode_and_fit(&png(1920, 1080), 1280, 0).unwrap();
    assert_eq!((d.w, d.h), (1280, 720));
}

#[test]
fn the_jellyfin_request_asks_for_the_texture_width() {
    let url = "http://j/Items/1/Images/Backdrop/0?tag=t&maxWidth=1280";
    assert_eq!(
        width_url(url, 3840),
        "http://j/Items/1/Images/Backdrop/0?tag=t&maxWidth=3840"
    );
    assert_eq!(
        width_url(url, 512),
        "http://j/Items/1/Images/Backdrop/0?tag=t&maxWidth=512"
    );
    assert!(!width_url(url, 512).contains("quality="));
    assert_eq!(sized_url(url, (1920, 0), false), width_url(url, 1920));
    let card = sized_url(
        "http://j/Items/1/Images/Primary?tag=t&maxWidth=640",
        (240, 360),
        false,
    );
    assert!(card.ends_with("maxWidth=240&maxHeight=360"));
}

#[test]
fn tile_sizes_come_from_the_drawn_width() {
    let l = Limits::new(GPU_MAX_DIM, DESKTOP_MEM);
    assert_eq!(art_size::tile_size(Role::Poster, 200, &l), (256, 384));
    assert_eq!(art_size::tile_size(Role::Poster, 420, &l), (512, 768));
    assert_eq!(art_size::tile_size(Role::Still, 380, &l), (384, 216));
}

#[test]
fn art_memory_is_what_the_device_and_a_limited_group_leave_free() {
    let art = |available: u64, group: Option<(u64, u64)>| {
        art_size::memory_for_art(available << 20, 2000 << 20, group)
    };
    let group = |limit: u64, free: u64| Some((limit << 20, free << 20));
    assert_eq!(art(900, None), 900 << 20);
    assert_eq!(art(900, group(500, 200)), 200 << 20);
    assert_eq!(art(100, group(500, 200)), 100 << 20);
    assert_eq!(art(900, group(2000, 200)), 900 << 20);
}

#[test]
fn memory_budget_differs_by_platform_and_fits_a_4k_hero() {
    let desktop = Limits::new(GPU_MAX_DIM, DESKTOP_MEM);
    let tv = Limits::new(GPU_MAX_DIM, art_size::WEBOS_MEM_AVAILABLE);
    assert_eq!(desktop.max_backdrop_width(), 3840);
    assert!(tv.max_backdrop_width() < desktop.max_backdrop_width());
    let tv_group = Limits::group_bytes(tv.max_backdrop_width());
    assert!(art_size::BACKDROP_LIVE_GROUPS as u64 * tv_group <= tv.budget_bytes);
    let rgba_4k = 3840u64 * 2160 * 4;
    assert_eq!(rgba_4k, 33_177_600);
    assert!(
        art_size::BACKDROP_LIVE_GROUPS as u64 * Limits::group_bytes(3840) <= desktop.budget_bytes
    );
    let small_gpu = Limits::new(2048, DESKTOP_MEM);
    assert_eq!(small_gpu.max_backdrop_width(), 1920);
}

#[cfg(target_os = "linux")]
#[test]
fn four_k_decode_costs_about_what_the_library_decode_and_resize_cost_on_this_host() {
    let bytes = png(3840, 2160);
    let cpu_ms = |work: &dyn Fn() -> (u32, u32)| {
        let before = tv_app::thread_clock::mark();
        assert_eq!(work(), (1920, 1080));
        tv_app::thread_clock::Span::between(&before, &tv_app::thread_clock::mark()).cpu_ms
    };
    let mut ours = Vec::new();
    let mut reference = Vec::new();
    for _ in 0..5 {
        ours.push(cpu_ms(&|| {
            let d = decode_and_fit(&bytes, 1920, 0).unwrap();
            (d.w, d.h)
        }));
        reference.push(cpu_ms(&|| {
            let img = image::load_from_memory(&bytes)
                .unwrap()
                .resize_exact(1920, 1080, tv_app::images::DOWNSCALE_FILTER)
                .to_rgba8();
            img.dimensions()
        }));
    }
    ours.sort_by(|a, b| a.total_cmp(b));
    reference.sort_by(|a, b| a.total_cmp(b));
    let (ours, reference) = (ours[2], reference[2]);
    eprintln!("4k to 1920 decode median {ours:.0} ms cpu, library alone {reference:.0} ms");
    assert!(
        ours < 2.0 * reference,
        "{ours:.0} ms is a second decode or resize over {reference:.0} ms"
    );
}
