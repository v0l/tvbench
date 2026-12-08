use std::sync::Arc;

use tv_app::app::App;
use tv_app::data::{Data, default_registry};
use tv_app::scenes::{SIZES, violations};
use tv_app::stage::Stage;
use tv_core::media::MediaId;
use glass_bench_render::Gpu;
use glass_bench_render::image_out::write_png;

type Boxes = Vec<(String, f32, f32, f32, f32)>;

fn sizes() -> Vec<(f32, f32)> {
    let mut s = SIZES.to_vec();
    s.push((1278.0, 1390.0));
    s
}

fn demo_id(n: u32) -> MediaId {
    MediaId::new("demo", format!("movie-{n}"))
}

fn details_boxes(st: &mut Stage, id: &MediaId, w: f32, h: f32, shot: Option<&str>) -> Boxes {
    details_with(st, id, w, h, shot, 8, Vec::new())
}

fn details_with(
    st: &mut Stage,
    id: &MediaId,
    w: f32,
    h: f32,
    shot: Option<&str>,
    channels: u32,
    takes: Vec<tv_core::badges::Bitstream>,
) -> Boxes {
    let mut a = App::with_data(Data::new(default_registry()));
    a.env.audio.force(channels, takes);
    a.wait_loaded();
    a.open_details(id);
    for _ in 0..8 {
        a.settle(0.5);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
    }
    let p = a.paint(st, w, h);
    let boxes = st.r.measured_text_boxes(&p);
    if let Some(path) = shot {
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        write_png(std::path::Path::new(path), fw, fh, &rgba).unwrap();
    }
    boxes
}

fn pill_boxes<'a>(boxes: &'a Boxes, texts: &[&str]) -> Vec<&'a (String, f32, f32, f32, f32)> {
    boxes
        .iter()
        .filter(|b| texts.iter().any(|t| b.0 == *t))
        .collect()
}

#[test]
fn details_badges_fit_the_meta_row_at_every_size_and_portrait() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    for (w, h) in sizes() {
        let boxes = details_boxes(&mut st, &demo_id(4), w, h, None);
        let pills = pill_boxes(&boxes, &["4K", "HDR10", "Dolby Atmos 7.1", "HEVC"]);
        if pills.len() != 4 {
            failures.push(format!("{w}x{h}: {} of 4 badge texts drawn", pills.len()));
            continue;
        }
        let y = pills[0].2;
        for p in &pills {
            if (p.2 - y).abs() > 1.0 {
                failures.push(format!("{w}x{h}: badge {:?} wrapped to another row", p.0));
            }
            if p.1 + p.3 > w || p.2 + p.4 > h {
                failures.push(format!("{w}x{h}: badge {:?} clipped", p.0));
            }
        }
        for pair in pills.windows(2) {
            if pair[0].1 + pair[0].3 > pair[1].1 {
                failures.push(format!("{w}x{h}: {:?} overlaps {:?}", pair[0].0, pair[1].0));
            }
        }
        for v in violations(&boxes, w, h, 0.0) {
            failures.push(format!("{w}x{h}: {v}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_sd_item_shows_sd_and_no_hdr_badge() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let boxes = details_boxes(&mut st, &demo_id(1), 1920.0, 1080.0, None);
    assert!(boxes.iter().any(|b| b.0 == "SD"));
    assert!(boxes.iter().any(|b| b.0 == "AAC 2.0"));
    assert!(!boxes.iter().any(|b| b.0.contains("HDR")));
    assert!(!boxes.iter().any(|b| b.0 == "4K" || b.0 == "1080p"));
}

#[test]
fn the_note_under_the_audio_line_says_what_this_box_plays() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let lesser = details_with(&mut st, &demo_id(4), 1920.0, 1080.0, None, 6, Vec::new());
    assert!(
        lesser.iter().any(|b| b.0 == "plays as 5.1 on this box"),
        "{lesser:?}"
    );
    let exact = details_with(
        &mut st,
        &demo_id(4),
        1920.0,
        1080.0,
        None,
        2,
        vec![tv_core::badges::Bitstream::TrueHd],
    );
    assert!(!exact.iter().any(|b| b.0.contains("plays as")));
}

#[test]
fn home_tiles_carry_only_resolution_and_hdr() {
    let it = {
        let ctx = tv_core::provider::Ctx::default();
        Data::new(default_registry())
            .details_blocking(&ctx, &demo_id(4))
            .unwrap()
            .item
    };
    let b = it.badges();
    let tile: Vec<&str> = b.tile().iter().map(|b| b.short()).collect();
    assert_eq!(tile, ["4K", "HDR10"]);
}

#[test]
fn home_cards_draw_the_corner_pills() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::with_data(Data::new(default_registry()));
    a.wait_loaded();
    let mut seen = false;
    for _ in 0..8 {
        a.settle(0.5);
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, 1920.0, 1080.0);
        seen |= p
            .text_runs()
            .iter()
            .any(|t| t == "SD" || t == "1080p" || t == "4K");
    }
    assert!(seen, "no resolution corner pill on Home");
}

#[test]
fn stills_of_a_4k_atmos_item_and_an_sd_item() {
    let dir = std::path::Path::new("../../target/shots");
    std::fs::create_dir_all(dir).unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (name, id) in [("badges_4k_atmos", 4), ("badges_sd", 1)] {
        for (w, h) in [(1920.0, 1080.0), (1278.0, 1390.0)] {
            let path = dir.join(format!("{name}_{w}x{h}.png"));
            details_boxes(&mut st, &demo_id(id), w, h, path.to_str());
            assert!(path.exists());
        }
    }
}
