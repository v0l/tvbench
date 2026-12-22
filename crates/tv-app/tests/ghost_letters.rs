use std::sync::Arc;

use glass_bench_core::geom::Rect;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::media::{MediaId, MediaItem, MediaKind};

fn item() -> MediaItem {
    let mut m = MediaItem::new(MediaId::new("demo", "ghost"), MediaKind::Movie, "Zebra");
    m.runtime_secs = Some(5400);
    m
}

fn count_text(p: &glass_bench_render::Painter, needle: &str) -> usize {
    p.text_runs()
        .iter()
        .filter(|t| t.as_str() == needle)
        .count()
}

#[test]
fn the_placeholder_letter_is_gone_once_the_poster_has_faded_in() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let m = item();
    let rect = Rect::new(100.0, 100.0, 208.0, 312.0);
    let mut shown_early = false;
    let mut gone_late = false;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut i = 0;
    while std::time::Instant::now() < deadline {
        i += 1;
        st.begin_frame(1.0 / 60.0);
        let mut p = glass_bench_render::Painter::new(960.0, 540.0);
        tv_app::ui::card(&mut st, &mut p, &m, rect, tv_app::ui::card_look(0.0));
        let letters = count_text(&p, "Z");
        if i == 1 {
            shown_early = letters == 1;
        }
        if letters == 0
            && st
                .poster_for(&m, 2.0 / 3.0, 240.0)
                .map(|r| r.fade >= 0.999)
                .unwrap_or(false)
        {
            gone_late = true;
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
        if gone_late {
            break;
        }
    }
    assert!(shown_early, "the letter stands in while the poster loads");
    assert!(gone_late, "no ghost letter under a fully loaded poster");
    let _ = App::new;
}
