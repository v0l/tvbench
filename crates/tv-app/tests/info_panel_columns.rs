use std::sync::Arc;

use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::app::App;
use tv_app::overlay::{Focus, Menu};
use tv_app::stage::Stage;
use tv_core::media::MediaId;

const REPORTED: [(f32, f32); 4] = [
    (650.0, 300.0),
    (660.0, 450.0),
    (390.0, 844.0),
    (360.0, 640.0),
];

fn open(w: f32, h: f32) -> (App, Stage) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    app.use_fake_player();
    app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    app.wait_loaded();
    app.set_video_live(true);
    app.fake_event(PlayerEvent::Duration(600.0));
    app.fake_event(PlayerEvent::Position(2.0));
    for _ in 0..3 {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(&mut st, w, h);
    }
    for down in [true, false] {
        app.input(Event::Key {
            key: KeyName::Char('i'),
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
    for _ in 0..8 {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(&mut st, w, h);
    }
    assert!(matches!(
        app.controls.overlay.focus,
        Focus::Menu(Menu::Stats, _)
    ));
    (app, st)
}

#[test]
fn a_small_window_shows_the_panel_as_one_column_inside_the_panel() {
    for (w, h) in REPORTED {
        let (mut app, mut st) = open(w, h);
        let p = app.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        let panel = app.player_hits.menu_rect.expect("panel painted");
        let lay = tv_app::layout::Layout::new(w, h, 0);
        let title_x = |t: &str| {
            boxes
                .iter()
                .find(|b| b.0 == t && b.2 >= panel.y && b.2 < panel.bottom())
                .map(|b| b.1)
        };
        let left = title_x("Playback");
        if let (Some(left), Some(right)) = (left, title_x("HDR")) {
            assert!(
                (right - left).abs() < 2.0,
                "{w}x{h}: the HDR section sits beside Playback ({left} and {right}), two columns do not fit"
            );
        }
        for b in &boxes {
            if b.2 >= panel.y && b.2 <= panel.bottom() && b.1 >= panel.x && b.1 < panel.right() {
                assert!(
                    b.1 + b.3 <= panel.right() + 1.0,
                    "{w}x{h}: {:?} ends at {} past the panel edge {}",
                    b.0,
                    b.1 + b.3,
                    panel.right()
                );
            }
        }
        assert!(
            panel.right() * lay.scale <= w + 1.0,
            "{w}x{h}: panel past the window"
        );
    }
}
