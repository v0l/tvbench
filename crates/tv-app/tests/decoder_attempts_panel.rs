#![cfg(all(target_os = "linux", feature = "desktop"))]

use std::sync::Arc;

use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use lumina_video_core::decode_attempts::{DecodeOptions, DeviceReport};
use lumina_video_core::player_api::PlayerEvent;
use tv_app::app::App;
use tv_app::player::FakeBehaviour;
use tv_app::scenes::{rect_violations, violations};
use tv_app::stage::Stage;
use tv_core::media::MediaId;

const SIZES: [(f32, f32); 3] = [(1280.0, 720.0), (390.0, 844.0), (412.0, 900.0)];
const GB: f64 = 1024.0 * 1024.0 * 1024.0;

fn report(n: u32, free_gb: f64) -> DeviceReport {
    DeviceReport {
        key: format!("cuda:{n}"),
        free_bytes: Some((free_gb * GB) as u64),
        total_bytes: Some((95.6 * GB) as u64),
    }
}

const GPU0: &str = "hwmedia:nvidia:0000:01:00.0";
const GPU1: &str = "hwmedia:nvidia:0000:21:00.0";

fn options() -> DecodeOptions {
    let devices: Vec<lumina_video_core::decode_open::Device> = ["0000:01:00.0", "0000:21:00.0"]
        .iter()
        .enumerate()
        .map(|(index, node)| lumina_video_core::decode_open::Device {
            backend: "nvidia",
            index,
            ordinal: index,
            node: node.to_string(),
            pci_bus_id: Some(node.to_string()),
        })
        .collect();
    let mut candidates: Vec<_> = devices
        .iter()
        .map(lumina_video_core::decode_open::Device::candidate)
        .collect();
    candidates.push(
        lumina_video_core::decode_attempts::DecodeCandidate::software(
            lumina_video_core::decode_open::SOFTWARE,
            0,
        ),
    );
    assert_eq!(candidates[0].factory, GPU0);
    assert_eq!(candidates[1].factory, GPU1);
    DecodeOptions {
        candidates,
        devices: vec![report(0, 1.8), report(1, 94.4)],
    }
}

fn frame(app: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
}

fn open(behave: &[(&str, &str, FakeBehaviour)], w: f32, h: f32, play_after: bool) -> (App, Stage) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    app.use_fake_player();
    {
        let fake = app.playback.fake.as_ref().unwrap();
        let mut f = fake.lock().unwrap();
        f.options = options();
        for (factory, device, b) in behave {
            f.behaviours
                .push((factory.to_string(), Some(device.to_string()), b.clone()));
        }
    }
    app.start_playback_for_scene(MediaId::new("demo", "movie-4"));
    app.wait_loaded();
    app.set_video_live(true);
    for _ in 0..4 {
        app.step(1.0 / 60.0);
    }
    if play_after {
        app.fake_event(PlayerEvent::Duration(600.0));
        app.fake_event(PlayerEvent::Position(2.0));
    }
    frame(&mut app, &mut st, w, h, 3);
    for down in [true, false] {
        app.input(Event::Key {
            key: KeyName::Char('i'),
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
    frame(&mut app, &mut st, w, h, 6);
    (app, st)
}

fn rows_of(app: &App) -> Vec<(String, String)> {
    tv_app::info_panel::flat_rows(app.controls.info.as_ref().expect("the panel has rows"))
        .into_iter()
        .map(|r| (r.label, r.value))
        .collect()
}

fn still(app: &mut App, st: &mut Stage, w: f32, h: f32, name: &str) {
    let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") else {
        return;
    };
    let p = app.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let path = std::path::Path::new(&dir).join(format!("{name}-{}x{}.png", w as u32, h as u32));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}

fn no_overlap(app: &mut App, st: &mut Stage, w: f32, h: f32) {
    let p = app.paint(st, w, h);
    let boxes = st.r.measured_text_boxes(&p);
    let rects: Vec<Rect> = p.panel_rects().into_iter().filter(|r| r.w > 14.0).collect();
    let mut found = violations(&boxes, w, h, h);
    found.extend(rect_violations(&boxes, &rects, w, h, h));
    assert!(found.is_empty(), "{w}x{h}: {found:?}");
}

#[test]
fn the_attempts_block_explains_a_software_fallback_before_the_first_frame() {
    for (w, h) in SIZES {
        let (mut app, mut st) = open(
            &[
                (
                    GPU0,
                    "cuda:0",
                    FakeBehaviour::FailInit("CUDA_ERROR_OUT_OF_MEMORY".into()),
                ),
                (GPU1, "cuda:1", FakeBehaviour::FailNegotiation),
            ],
            w,
            h,
            true,
        );
        let rows = rows_of(&app);
        let tried: Vec<_> = rows.iter().filter(|r| r.0.starts_with("Tried")).collect();
        assert_eq!(tried.len(), 3, "{rows:?}");
        assert!(tried[2].1.ends_with("playing"), "{tried:?}");
        assert_eq!(
            rows.iter().find(|r| r.0 == "Decoder").unwrap().1,
            "ffmpeg software, software"
        );
        assert!(tried[0].1.contains("hwmedia nvidia"), "{tried:?}");
        assert!(tried[0].1.contains("could not accept"), "{tried:?}");
        assert!(tried[2].1.starts_with("ffmpeg software"), "{tried:?}");
        assert!(
            tried[1]
                .1
                .contains("out of memory, 1.8 GB free, needs about"),
            "{tried:?}"
        );
        let result = rows
            .iter()
            .find(|r| r.0 == "Decoder result")
            .expect("the verdict row");
        assert!(
            result.1.starts_with("no hardware decoder could start:"),
            "{result:?}"
        );
        no_overlap(&mut app, &mut st, w, h);
        still(&mut app, &mut st, w, h, "decoder-attempts-software");
    }
}

#[test]
fn the_attempts_show_before_any_frame_has_played() {
    let (app, _st) = open(
        &[(GPU1, "cuda:1", FakeBehaviour::FailNegotiation)],
        1280.0,
        720.0,
        false,
    );
    let rows = rows_of(&app);
    assert!(rows.iter().any(|r| r.0.starts_with("Tried")), "{rows:?}");
}

#[test]
fn the_winner_gpu_shows_in_the_decoder_row_and_every_attempt_is_listed() {
    for (w, h) in SIZES {
        let (mut app, mut st) = open(
            &[(GPU1, "cuda:1", FakeBehaviour::FailNegotiation)],
            w,
            h,
            true,
        );
        let rows = rows_of(&app);
        let decoder = rows.iter().find(|r| r.0 == "Decoder").unwrap();
        assert_eq!(decoder.1, "hwmedia nvidia on GPU 0", "{rows:?}");
        let tried: Vec<_> = rows.iter().filter(|r| r.0.starts_with("Tried")).collect();
        assert_eq!(tried.len(), 2, "{rows:?}");
        assert!(tried[1].1.ends_with("playing"), "{tried:?}");
        assert!(rows.iter().all(|r| r.0 != "Decoder result"));
        no_overlap(&mut app, &mut st, w, h);
        still(&mut app, &mut st, w, h, "decoder-attempts-gpu");
    }
}
