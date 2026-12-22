use std::sync::Arc;

use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::app::App;
use tv_app::overlay::{Focus, Menu};
use tv_app::stage::Stage;
use tv_core::media::MediaId;

const SIZES: [(f32, f32); 9] = [
    (650.0, 300.0),
    (660.0, 450.0),
    (390.0, 844.0),
    (412.0, 900.0),
    (360.0, 640.0),
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
    (700.0, 400.0),
];

fn open(live: bool, w: f32, h: f32) -> (App, Stage) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    app.use_fake_player();
    app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    app.wait_loaded();
    app.set_video_live(true);
    app.playback.session.as_mut().unwrap().live = live;
    app.fake_event(PlayerEvent::Duration(600.0));
    app.fake_event(PlayerEvent::Position(2.0));
    for _ in 0..3 {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(&mut st, w, h);
    }
    app.open_info_tab(Menu::Stats);
    for _ in 0..8 {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(&mut st, w, h);
    }
    assert!(matches!(
        app.controls.overlay.focus,
        Focus::Menu(Menu::Stats, _)
    ));
    let _ = (KeyName::Other, Mods::default(), Event::PointerLeft);
    (app, st)
}

#[test]
fn nothing_of_the_panel_leaves_the_window_at_the_reported_sizes() {
    let mut bad = Vec::new();
    for live in [false, true] {
        for (w, h) in SIZES {
            let (mut app, mut st) = open(live, w, h);
            let p = app.paint(&mut st, w, h);
            let lay = tv_app::layout::Layout::new(w, h, 0);
            let panel = app.player_hits.menu_rect.expect("panel painted");
            let (px, py, pr, pb) = (
                panel.x * lay.scale,
                panel.y * lay.scale,
                panel.right() * lay.scale,
                panel.bottom() * lay.scale,
            );
            if px < -1.0 || py < -1.0 || pr > w + 1.0 || pb > h + 1.0 {
                bad.push(format!("{w}x{h} live {live}: panel ({px:.0},{py:.0})-({pr:.0},{pb:.0}) leaves the window"));
            }
            for b in st.r.measured_text_boxes(&p) {
                let inside_panel = b.2 >= py - 1.0 && b.2 <= pb && b.1 >= px - 1.0 && b.1 < pr;
                if !inside_panel {
                    continue;
                }
                if b.1 < -1.0 || b.2 < -1.0 || b.1 + b.3 > w + 1.0 || b.2 + b.4 > h + 1.0 {
                    bad.push(format!(
                        "{w}x{h} live {live}: {:?} at ({:.0},{:.0}) size {:.0}x{:.0} leaves the window",
                        b.0, b.1, b.2, b.3, b.4
                    ));
                }
                if b.1 + b.3 > pr + 1.0 {
                    bad.push(format!(
                        "{w}x{h} live {live}: {:?} ends at {:.0}, past the panel edge {pr:.0}",
                        b.0,
                        b.1 + b.3
                    ));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} problems: {:#?}",
        bad.len(),
        &bad[..bad.len().min(15)]
    );
}
