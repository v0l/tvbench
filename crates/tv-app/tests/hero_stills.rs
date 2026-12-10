use std::sync::Arc;
use std::time::{Duration, Instant};

use glass_bench_render::{Color, Gpu, Painter, Rect};
use tv_app::art_size::Limits;
use tv_app::images::{DiskCache, Fetcher, ImageSource};
use tv_app::stage::Stage;
use tv_app::ui::Backdrop;
use tv_core::media::{Image, ImageKind, MediaId, MediaItem, MediaKind};

struct Fake(u32, u32);

fn width_of(url: &str) -> u32 {
    url.split(['?', '&'])
        .find_map(|p| p.strip_prefix("maxWidth="))
        .and_then(|v| v.parse().ok())
        .unwrap_or(u32::MAX)
}

impl Fetcher for Fake {
    fn fetch(&self, s: &ImageSource) -> Result<Vec<u8>, String> {
        let ImageSource::Url(u) = s else {
            return Err("no".into());
        };
        let (sw, sh) = (self.0, self.1);
        let w = width_of(u).min(sw);
        let h = (sh as u64 * w as u64 / sw as u64) as u32;
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let px = x as f32 * sw as f32 / w as f32;
            let py = y as f32 * sh as f32 / h as f32;
            let grid = (px % 96.0 < 2.0 || py % 96.0 < 2.0) as u8 * 180;
            let ring = (((fx - 0.5).powi(2) + ((fy - 0.5) * 0.5625).powi(2)).sqrt() * sw as f32 / 12.0)
                .sin()
                > 0.0;
            let base = if ring { 70 } else { 20 };
            image::Rgba([
                (fx * 160.0) as u8 / 2 + base + grid / 2,
                (fy * 160.0) as u8 / 2 + base + grid / 2,
                120,
                255,
            ])
        });
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

fn item(src: (u32, u32)) -> MediaItem {
    let mut it = MediaItem::new(MediaId::new("jf", "1"), MediaKind::Movie, "Fixture");
    it.artwork.push(Image {
        kind: ImageKind::Backdrop,
        url: Some("http://jf.test/Items/1/Images/Backdrop/0?tag=t&maxWidth=1280".into()),
        blurhash: None,
        accent: None,
        seed: 1,
        size: Some(src),
    });
    it
}

fn shot(dir: &str, name: &str, src: (u32, u32), win: (u32, u32), before: bool) {
    let cache = std::env::temp_dir().join(format!("hero-still-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache);
    let mut st = Stage::with_fetcher(
        Arc::new(Gpu::headless().unwrap()),
        Arc::new(Fake(src.0, src.1)),
        DiskCache::new(cache, 512 << 20),
    )
    .unwrap();
    if before {
        st.tex.limits = Limits::new(512, 8 << 30);
    }
    let it = item(src);
    let mut bd = Backdrop::default();
    let want = if before { 512 } else { win.0.min(src.0).min(3840) };
    let (w, h) = (win.0 as f32, win.1 as f32);
    st.tex.view = win;
    st.tex.ui_scale = 1.0;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        st.begin_frame(1.0 / 30.0);
        bd.show(&mut st, &it, true);
        bd.step(1.0);
        let ready = st.backdrop_for(&it);
        if ready.map(|r| r.size.0 >= want.min(ready.unwrap().size.0.max(want)) && r.fade >= 1.0 && r.size.0 >= want).unwrap_or(false)
            || Instant::now() > deadline
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..3 {
        st.begin_frame(1.0 / 30.0);
        bd.step(1.0);
    }
    let mut p = Painter::new(w, h);
    bd.paint(&mut st, &mut p, Rect::new(0.0, 0.0, w, h), (0.0, 0.0));
    p.fill(Rect::new(0.0, h * 0.6, w, h * 0.4), 0.0, Color::new(0.0, 0.0, 0.0, 0.35));
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    glass_bench_render::image_out::write_png(
        &std::path::Path::new(dir).join(format!("{name}.png")),
        fw,
        fh,
        &rgba,
    )
    .unwrap();
}

#[test]
fn hero_stills_when_asked() {
    let Ok(dir) = std::env::var("TVBENCH_STILLS_DIR") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for (src, label) in [((1920, 1080), "src1080"), ((3840, 2160), "src2160")] {
        for win in [(1280, 720), (1920, 1080), (3840, 2160), (390, 844)] {
            for (before, tag) in [(true, "before"), (false, "after")] {
                shot(&dir, &format!("hero_{label}_{}x{}_{tag}", win.0, win.1), src, win, before);
            }
        }
    }
}
