use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use glass_bench_render::Gpu;
use tv_app::art_size::{self, Limits};
use tv_app::images::{DiskCache, Fetcher, ImageSource};
use tv_app::stage::Stage;
use tv_core::media::{Image, ImageKind, MediaId, MediaItem, MediaKind};

const SOURCE: (u32, u32) = (3840, 2160);

struct FakeJellyfin {
    full_delay: Duration,
}

fn width_of(url: &str) -> u32 {
    url.split(['?', '&'])
        .find_map(|p| p.strip_prefix("maxWidth="))
        .and_then(|v| v.parse().ok())
        .unwrap_or(SOURCE.0)
}

fn fixture(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        let stripe = (!(x * 64 / w + y * 36 / h + seed).is_multiple_of(2)) as u32 * 40;
        let on_line = (x * 1920 / w).is_multiple_of(120) || (y * 1080 / h).is_multiple_of(120);
        let edge = on_line as u32 * 150;
        let r = (x * 200 / w / 2 + stripe + edge).min(255) as u8;
        let g = (y * 200 / h / 2 + stripe + edge).min(255) as u8;
        image::Rgba([r, g, (90 + seed).min(255) as u8, 255])
    });
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

impl Fetcher for FakeJellyfin {
    fn fetch(&self, s: &ImageSource) -> Result<Vec<u8>, String> {
        let ImageSource::Url(u) = s else {
            return Err("no".into());
        };
        let w = width_of(u).min(SOURCE.0);
        if w > art_size::PLACEHOLDER_WIDTH {
            std::thread::sleep(self.full_delay);
            tv_wait::until("the full size fetch to be let go", || {
                !HELD.load(Ordering::SeqCst)
            });
        }
        let h = (SOURCE.1 as u64 * w as u64 / SOURCE.0 as u64) as u32;
        Ok(fixture(w, h, u.len() as u32 % 7))
    }
}

static HELD: AtomicBool = AtomicBool::new(false);

fn item(n: u32) -> MediaItem {
    let mut it = MediaItem::new(
        MediaId::new("jf", n.to_string()),
        MediaKind::Movie,
        "Fixture",
    );
    it.artwork.push(Image {
        kind: ImageKind::Backdrop,
        url: Some(format!(
            "http://jf.test/Items/{n}/Images/Backdrop/0?tag=t{n}&maxWidth=1280"
        )),
        blurhash: None,
        accent: None,
        seed: n as u64,
        size: Some(SOURCE),
    });
    it
}

fn stage(delay_ms: u64, tag: &str) -> Stage {
    let dir = std::env::temp_dir().join(format!("hero-art-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let fetcher = Arc::new(FakeJellyfin {
        full_delay: Duration::from_millis(delay_ms),
    });
    Stage::with_fetcher(
        Arc::new(Gpu::headless().unwrap()),
        fetcher,
        DiskCache::new(dir, 512 << 20),
    )
    .unwrap()
}

fn frame(st: &mut Stage, it: &MediaItem) -> Option<tv_app::textures::Ready> {
    st.begin_frame(1.0 / 60.0);
    st.backdrop_for(it)
}

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        .unwrap_or(0)
}

#[test]
fn the_small_version_shows_first_and_the_full_size_replaces_it_in_place() {
    let mut st = stage(400, "swap");
    st.tex.view = (1920, 1080);
    let it = item(1);
    let mut first = None;
    let mut last = None;
    tv_wait::until("the full backdrop to fade in", || {
        let r = frame(&mut st, &it);
        if first.is_none() {
            first = r;
        }
        last = r;
        r.is_some_and(|r| r.size.0 == 1920 && r.fade >= 1.0)
    });
    let first = first.expect("placeholder shown before the full size");
    assert_eq!(first.size.0, art_size::PLACEHOLDER_WIDTH);
    let last = last.unwrap();
    assert_eq!(last.size, (1920, 1080));
    assert_eq!(first.size.0 * 9 / 16, 288);
}

#[test]
fn a_1920_source_in_a_1280_window_decodes_at_least_the_window_and_at_most_the_source() {
    let mut st = stage(0, "win");
    st.tex.view = (1280, 720);
    let mut it = item(2);
    it.artwork[0].size = Some((1920, 1080));
    let mut got = None;
    tv_wait::until("the window sized backdrop", || {
        got = frame(&mut st, &it).filter(|r| r.size.0 >= 1280);
        got.is_some()
    });
    let w = got.expect("full size arrived").size.0;
    assert!((1280..=1920).contains(&w));
}

#[test]
fn twenty_hero_changes_keep_live_backdrops_to_the_current_and_the_next() {
    let mut st = stage(0, "many");
    st.tex.view = (1920, 1080);
    let before = rss_kb();
    let budget = st.tex.limits.budget_bytes as usize;
    let mut peak_bytes = 0;
    let mut peak_live = 0;
    for n in 0..20u32 {
        let it = item(100 + n);
        tv_wait::until("the next hero backdrop", || {
            let r = frame(&mut st, &it);
            peak_live = peak_live.max(st.tex.live_backdrop_textures());
            peak_bytes = peak_bytes.max(st.r.texture_bytes());
            r.is_some_and(|r| r.size.0 == 1920)
        });
    }
    st.begin_frame(0.0);
    let per_group = 3;
    assert!(
        peak_live <= art_size::BACKDROP_LIVE_GROUPS * per_group,
        "live {peak_live}"
    );
    eprintln!(
        "textures {} live {}",
        st.r.texture_count(),
        st.tex.live_backdrop_textures()
    );
    assert!(st.r.texture_count() <= art_size::BACKDROP_LIVE_GROUPS * per_group + 2);
    assert!(peak_bytes <= budget, "{peak_bytes} bytes against {budget}");
    eprintln!(
        "peak texture bytes {peak_bytes}, rss before {before} kB, peak {} kB",
        rss_kb()
    );
}

#[test]
fn a_4k_backdrop_texture_fits_the_budget_with_its_mips() {
    let l = Limits::detect(8192);
    assert_eq!(l.max_backdrop_width(), 3840);
    let bytes = 3840usize * 2160 * 4;
    assert_eq!(bytes, 33_177_600);
    assert!(bytes as u64 * 4 / 3 < l.budget_bytes);
}

#[test]
fn ui_is_not_blocked_while_a_4k_backdrop_decodes() {
    let mut st = stage(0, "gap");
    st.tex.view = (3840, 2160);
    let it = item(300);
    HELD.store(true, Ordering::SeqCst);
    for _ in 0..120 {
        let r = frame(&mut st, &it);
        assert!(
            r.is_none_or(|r| r.size.0 < 3840),
            "the full size arrived while its fetch was held"
        );
    }
    HELD.store(false, Ordering::SeqCst);
    tv_wait::until("the 4k backdrop", || {
        frame(&mut st, &it).is_some_and(|r| r.size.0 == 3840)
    });
}
