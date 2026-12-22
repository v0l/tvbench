use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::overlay_view::{Subtitle, plate_rect};
use tv_app::stage::Stage;
use tv_app::subtitle_prefs::{ROWS, Row, SubtitlePrefs};

type Boxes = Vec<(String, f32, f32, f32, f32)>;

fn shot(st: &mut Stage, app: &mut App) -> (Boxes, Vec<glass_bench_core::geom::Rect>) {
    for _ in 0..4 {
        app.settle(0.3);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, 1920.0, 1080.0);
    }
    let p = app.paint(st, 1920.0, 1080.0);
    (st.r.measured_text_boxes(&p), p.panel_rects())
}

fn playing_app(st_gpu: Arc<Gpu>) -> (App, Stage) {
    let mut st = Stage::with_gpu(st_gpu).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    tv_app::scenes::enter_player(&mut app, tv_app::scenes::PlayerState::Subtitle).unwrap();
    let _ = &mut st;
    (app, st)
}

fn sub_box(boxes: &[(String, f32, f32, f32, f32)]) -> (f32, f32, f32, f32) {
    let b = boxes
        .iter()
        .find(|b| b.0.starts_with("Wait. Where did the lamp"))
        .expect("subtitle text is painted");
    (b.1, b.2, b.3, b.4)
}

fn plate_of(
    rects: &[glass_bench_core::geom::Rect],
    text: (f32, f32, f32, f32),
) -> Option<glass_bench_core::geom::Rect> {
    rects.iter().copied().find(|r| {
        r.x < text.0 && r.y < text.1 && r.right() > text.0 + text.2 && r.bottom() > text.1 + text.3
    })
}

#[test]
fn size_changes_the_text_height() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let (mut app, mut st) = playing_app(gpu);
    let (small_boxes, _) = shot(&mut st, &mut app);
    let before = sub_box(&small_boxes);
    app.env.settings.subtitles.step_size(2);
    app.controls.prefs.subtitles = app.env.settings.subtitles.clone();
    let (boxes, _) = shot(&mut st, &mut app);
    let after = sub_box(&boxes);
    assert!(after.3 > before.3 * 1.15, "{before:?} then {after:?}");
}

#[test]
fn plate_on_and_off_adds_and_removes_the_plate() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let (mut app, mut st) = playing_app(gpu);
    let (boxes, rects) = shot(&mut st, &mut app);
    assert!(
        plate_of(&rects, sub_box(&boxes)).is_some(),
        "plate expected"
    );
    app.env.settings.subtitles.plate = false;
    app.controls.prefs.subtitles = app.env.settings.subtitles.clone();
    let (boxes, rects) = shot(&mut st, &mut app);
    assert!(
        plate_of(&rects, sub_box(&boxes)).is_none(),
        "plate must be gone"
    );
}

#[test]
fn opacity_zero_removes_the_plate_and_changes_its_alpha_otherwise() {
    let mut p = SubtitlePrefs::default();
    let sub = |p: &SubtitlePrefs| Subtitle {
        text: "x".into(),
        size: p.size(),
        lines_from_bottom: 0.0,
        background: p.plate,
        opacity: p.opacity(),
    };
    p.opacity_index = 0;
    assert!(plate_rect(&sub(&p), 400.0, 60.0, 100.0, 100.0, 800.0).is_none());
    p.opacity_index = 2;
    let half = sub(&p);
    p.opacity_index = 4;
    let full = sub(&p);
    assert!(half.opacity < full.opacity);
    assert!(plate_rect(&half, 400.0, 60.0, 100.0, 100.0, 800.0).is_some());
}

#[test]
fn position_raises_the_text() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let (mut app, mut st) = playing_app(gpu);
    let (boxes, _) = shot(&mut st, &mut app);
    let low = sub_box(&boxes).1;
    app.env.settings.subtitles.step_position(2);
    app.controls.prefs.subtitles = app.env.settings.subtitles.clone();
    let (boxes, _) = shot(&mut st, &mut app);
    let high = sub_box(&boxes).1;
    assert!(high < low - 40.0, "{low} then {high}");
}

#[test]
fn delay_shifts_which_cue_is_shown() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let (mut app, _st) = playing_app(gpu);
    if let Some(f) = &app.playback.fake {
        f.lock().unwrap().subtitle_cues = vec![(100.0, 130.0, "Cue".to_string())];
    }
    app.fake_event(lumina_video_core::player_api::PlayerEvent::Position(99.0));
    app.settle(0.1);
    assert!(app.controls.subtitle_for(&app.playback).is_none());
    app.env.settings.subtitles.delay_tenths = -20;
    app.controls.prefs.subtitles = app.env.settings.subtitles.clone();
    assert_eq!(
        app.controls.subtitle_for(&app.playback).unwrap().text,
        "Cue"
    );
}

#[test]
fn the_settings_screen_changes_the_live_player_and_is_saved() {
    let dir = std::env::temp_dir().join(format!("tvb-subset-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut app = App::stress();
    app.persist_to(&dir);
    app.wait_loaded();
    app.open_tab(tv_app::nav::Destination::Settings.index());
    app.settle(0.5);
    let providers = app.settings_provider_rows();
    let _ = providers;
    app.go_to_settings_row(tv_app::view_settings::Pref::Subtitle(
        tv_app::subtitle_prefs::Row::Size,
    ));
    let first_sub = 0;
    for _ in 0..first_sub {
        app.press(Key::Down);
        app.settle(0.05);
    }
    app.press(Key::Right);
    app.press(Key::Right);
    assert_eq!(app.env.settings.subtitles.size_index, 4);
    assert_eq!(app.controls.prefs.subtitles.size_index, 4);
    app.press(Key::Down);
    app.press(Key::Select);
    assert!(!app.env.settings.subtitles.plate);
    for _ in 0..3 {
        app.press(Key::Down);
    }
    app.press(Key::Right);
    app.press(Key::Right);
    app.press(Key::Right);
    assert_eq!(app.env.settings.subtitles.delay_tenths, 3);
    let saved = SubtitlePrefs::load(&dir);
    assert_eq!(saved.size_index, 4);
    assert!(!saved.plate);
    assert_eq!(saved.delay_tenths, 3);
    assert_eq!(ROWS.len(), 5);
    let _ = (gpu, Row::Size);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cjk_and_arabic_subtitles_stay_inside_the_plate_and_the_window() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    for text in [
        "夜明けの港で、灯台守の娘は失われたオーケストラを探していた。長い旅の途中、嵐が来た。",
        "في الميناء عند الفجر، كانت ابنة حارس المنارة تبحث عن الأوركسترا المفقودة طوال الرحلة الطويلة.",
    ] {
        let (mut app, mut st) = playing_app(gpu.clone());
        app.set_scene_subtitle(text);
        let (boxes, rects) = shot(&mut st, &mut app);
        let b = boxes
            .iter()
            .find(|b| b.0 == text)
            .unwrap_or_else(|| panic!("{text} not painted"));
        assert!(
            b.1 >= 0.0 && b.1 + b.3 <= 1920.0,
            "{text}: x {} w {}",
            b.1,
            b.3
        );
        assert!(b.2 >= 0.0 && b.2 + b.4 <= 1080.0);
        let plate = plate_of(&rects, (b.1, b.2, b.3, b.4));
        assert!(plate.is_some(), "no plate behind {text}");
    }
}
