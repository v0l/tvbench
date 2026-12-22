use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Event, Mods, Point};
use glass_bench_render::Gpu;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::app::App;
use tv_app::overlay::{Focus, Menu};
use tv_app::stage::Stage;
use tv_core::media::MediaId;

const SIZES: [(f32, f32); 5] = [
    (650.0, 300.0),
    (660.0, 450.0),
    (390.0, 844.0),
    (360.0, 640.0),
    (1280.0, 720.0),
];

fn open(w: f32, h: f32) -> (App, Stage) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    app.use_fake_player();
    app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    app.wait_loaded();
    app.set_video_live(true);
    app.playback.session.as_mut().unwrap().live = false;
    app.fake_event(PlayerEvent::Duration(600.0));
    app.fake_event(PlayerEvent::Position(2.0));
    app.open_info_tab(Menu::Stats);
    for _ in 0..8 {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(&mut st, w, h);
    }
    (app, st)
}

fn frames(app: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
}

fn last_row_label(app: &App) -> String {
    let rows = tv_app::info_panel::flat_rows(app.controls.info.as_ref().unwrap());
    rows.last().unwrap().label.clone()
}

fn label_on_screen(app: &mut App, st: &mut Stage, w: f32, h: f32, label: &str) -> bool {
    let p = app.paint(st, w, h);
    let boxes = st.r.measured_text_boxes(&p);
    let panel = app.player_hits.menu_rect.unwrap();
    let lay = tv_app::layout::Layout::new(w, h, 0);
    boxes.iter().any(|b| {
        b.0 == label
            && b.2 >= panel.y * lay.scale - 1.0
            && b.2 + b.4 <= panel.bottom() * lay.scale + 1.0
            && b.1 + b.3 <= w + 1.0
    })
}

#[test]
fn the_last_row_can_be_reached_by_keys_and_by_the_wheel_at_small_sizes() {
    let mut bad = Vec::new();
    for (w, h) in SIZES {
        let (mut app, mut st) = open(w, h);
        let label = last_row_label(&app);
        let total = tv_app::info_panel::flat_rows(app.controls.info.as_ref().unwrap()).len();
        for _ in 0..total - 1 {
            app.press(Key::Down);
            frames(&mut app, &mut st, w, h, 1);
        }
        frames(&mut app, &mut st, w, h, 6);
        if !label_on_screen(&mut app, &mut st, w, h, &label) {
            bad.push(format!("{w}x{h}: keys did not bring {label:?} into view"));
        }

        let (mut app, mut st) = open(w, h);
        let lay = tv_app::layout::Layout::new(w, h, 0);
        let panel = app.player_hits.menu_rect.unwrap();
        let at = Point {
            x: (panel.x + panel.w * 0.25) * lay.scale,
            y: (panel.y + panel.h * 0.5) * lay.scale,
        };
        app.input(Event::PointerMoved(at));
        for _ in 0..80 {
            app.input(Event::Wheel {
                dx: 0.0,
                dy: -6.0,
                lines: true,
                mods: Mods::default(),
            });
            frames(&mut app, &mut st, w, h, 1);
        }
        frames(&mut app, &mut st, w, h, 6);
        let two_columns =
            app.player_hits.list_area.len() > 1 && app.player_hits.list_area[1].w > 0.0;
        let on = label_on_screen(&mut app, &mut st, w, h, &label);
        let other_col_label = tv_app::info_panel::flat_rows(app.controls.info.as_ref().unwrap())
            .iter()
            .rev()
            .find(|r| r.label != label)
            .map(|r| r.label.clone());
        if !on && !two_columns {
            bad.push(format!(
                "{w}x{h}: the wheel did not bring {label:?} into view"
            ));
        }
        let _ = (other_col_label, Focus::Hidden);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn below_the_two_column_width_the_panel_is_one_column() {
    for (w, h) in [(650.0, 300.0), (390.0, 844.0), (360.0, 640.0)] {
        let (app, _st) = open(w, h);
        let cols = app
            .player_hits
            .list_area
            .iter()
            .filter(|r| r.w > 0.0)
            .count();
        assert_eq!(cols, 1, "{w}x{h}: {cols} columns");
    }
}
