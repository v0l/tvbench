use std::sync::Arc;

use glass_bench_core::geom::Color;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::scenes::SIZES;
use tv_app::scenes::violations;
use tv_app::stage::Stage;
use tv_app::ui;
use tv_core::badges::BadgeKind;
use tv_core::media::MediaId;

type Boxes = Vec<(String, f32, f32, f32, f32)>;

fn sizes() -> Vec<(f32, f32)> {
    let mut s = SIZES.to_vec();
    s.push((1278.0, 1390.0));
    s
}

fn settle(a: &mut App, st: &mut Stage, w: f32, h: f32) -> Boxes {
    for _ in 0..8 {
        a.settle(0.5);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
    }
    let p = a.paint(st, w, h);
    st.r.measured_text_boxes(&p)
}

fn details_of(st: &mut Stage, key: &str, w: f32, h: f32) -> Boxes {
    let mut a = App::stress();
    a.env.audio.force(8, Vec::new());
    a.wait_loaded();
    a.open_details(&MediaId::new("demo", key));
    settle(&mut a, st, w, h)
}

fn check_row(boxes: &Boxes, texts: &[&str], w: f32, h: f32, tag: &str, failures: &mut Vec<String>) {
    let pills: Vec<_> = texts
        .iter()
        .filter_map(|t| boxes.iter().find(|b| b.0 == *t))
        .collect();
    if pills.len() != texts.len() {
        failures.push(format!(
            "{tag} {w}x{h}: {} of {} badges drawn",
            pills.len(),
            texts.len()
        ));
        return;
    }
    let y = pills[0].2;
    for p in &pills {
        if (p.2 - y).abs() > 1.0 {
            failures.push(format!("{tag} {w}x{h}: {:?} wrapped to another row", p.0));
        }
        if p.1 < 0.0 || p.1 + p.3 > w || p.2 + p.4 > h {
            failures.push(format!("{tag} {w}x{h}: {:?} clipped", p.0));
        }
    }
    for pair in pills.windows(2) {
        if pair[0].1 + pair[0].3 > pair[1].1 {
            failures.push(format!(
                "{tag} {w}x{h}: {:?} overlaps {:?}",
                pair[0].0, pair[1].0
            ));
        }
    }
    for v in violations(boxes, w, h, 0.0) {
        failures.push(format!("{tag} {w}x{h}: {v}"));
    }
}

#[test]
fn four_badges_with_long_genre_and_cjk_title_stay_on_one_row_at_every_size() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    for (w, h) in sizes() {
        let long = details_of(&mut st, "s-long", w, h);
        check_row(
            &long,
            &["4K", "HDR10+", "Dolby Atmos 7.1", "HEVC"],
            w,
            h,
            "long genre",
            &mut failures,
        );
        if long.iter().any(|b| b.0 == "SDH") {
            failures.push(format!("long genre {w}x{h}: a fifth badge was drawn"));
        }
        if let Some(meta) = long.iter().find(|b| b.0.starts_with("2019")) {
            let row = long.iter().find(|b| b.0 == "4K").unwrap();
            if meta.4 > row.4 * 1.5 {
                failures.push(format!("long genre {w}x{h}: meta line wrapped"));
            }
            if meta.2 + meta.4 > row.2 {
                failures.push(format!(
                    "long genre {w}x{h}: meta line runs into the badges"
                ));
            }
        } else {
            failures.push(format!("long genre {w}x{h}: no meta line"));
        }
        let cjk = details_of(&mut st, "s-cjk", w, h);
        check_row(
            &cjk,
            &["4K", "HLG", "Dolby Atmos 7.1", "HEVC"],
            w,
            h,
            "cjk",
            &mut failures,
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn search_rows_with_badges_keep_the_pills_off_the_title_and_runtime() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    for (w, h) in sizes() {
        let mut a = App::stress();
        a.env.audio.force(8, Vec::new());
        a.wait_loaded();
        a.search_for("paper");
        let mut boxes = settle(&mut a, &mut st, w, h);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while a.search_results().is_empty() && std::time::Instant::now() < deadline {
            a.wait_loaded();
            boxes = settle(&mut a, &mut st, w, h);
        }
        boxes = if a.search_results().is_empty() {
            boxes
        } else {
            settle(&mut a, &mut st, w, h)
        };
        if a.search_results().is_empty() {
            failures.push(format!("{w}x{h}: search returned nothing"));
            continue;
        }
        for t in ["104 min", "4K", "HDR10"] {
            if !boxes.iter().any(|b| b.0 == t) {
                failures.push(format!("{w}x{h}: {t:?} not drawn on the result card"));
            }
        }
        for v in violations(&boxes, w, h, 0.0) {
            failures.push(format!("{w}x{h}: {v}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn badge_text_keeps_its_contrast_with_high_contrast_on_and_off() {
    let over = |fill: Color, base: Color| Color {
        r: fill.r * fill.a + base.r * (1.0 - fill.a),
        g: fill.g * fill.a + base.g * (1.0 - fill.a),
        b: fill.b * fill.a + base.b * (1.0 - fill.a),
        a: 1.0,
    };
    let kinds = [
        BadgeKind::Resolution,
        BadgeKind::Hdr,
        BadgeKind::Audio,
        BadgeKind::VideoCodec,
        BadgeKind::Subtitles,
    ];
    let mut failures = Vec::new();
    for high in [false, true] {
        ui::set_high_contrast(high);
        for kind in kinds {
            let solid = kind == BadgeKind::Resolution;
            let (fill, _, ink) = glass_bench_ui::pill_colors(&ui::skin(), solid);
            let worst = [Color::BLACK, Color::hex(0x808080)]
                .into_iter()
                .map(|base| glass_bench_ui::contrast_ratio(ink, over(fill, base)))
                .fold(f32::MAX, f32::min);
            let need = if high { 7.0 } else { 4.5 };
            if worst < need {
                failures.push(format!("{kind:?} high={high}: {worst:.2} < {need}"));
            }
        }
    }
    ui::set_high_contrast(false);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
