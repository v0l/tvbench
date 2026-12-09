use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_app::webos_host::{HostEvent, Out, translate};
use tv_app::webos_input::{MediaKey, hint_names};
use tv_core::media::MediaId;

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn texts(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Vec<String> {
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, w, h);
    app.step(1.0 / 60.0);
    p.text_boxes().into_iter().map(|b| b.0).collect()
}

fn press(app: &mut App, scancode: i32) {
    for down in [true, false] {
        for out in translate(HostEvent::Key {
            scancode,
            down,
            repeat: false,
        }) {
            if let Out::Input(ev) = out {
                app.input(ev);
            }
        }
    }
}

fn home() -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(1.0);
    a
}

#[test]
fn the_hint_bar_shows_the_remote_names_at_1080p_and_4k() {
    for (w, h) in [(1920.0, 1080.0), (3840.0, 2160.0)] {
        let mut app = home();
        app.use_remote_key_names(hint_names());
        let mut st = stage();
        press(&mut app, 81);
        let t = texts(&mut app, &mut st, w, h);
        assert!(t.iter().any(|s| s == "OK"), "{w}x{h}: {t:?}");
        assert!(t.iter().any(|s| s == "Back"), "{w}x{h}: {t:?}");
        assert!(!t.iter().any(|s| s == "Esc" || s == "Enter"), "{w}x{h}: {t:?}");
    }
}

#[test]
fn the_hint_bar_keeps_keyboard_names_without_the_remote() {
    let mut app = home();
    let mut st = stage();
    press(&mut app, 81);
    let t = texts(&mut app, &mut st, 1920.0, 1080.0);
    assert!(!t.iter().any(|s| s == "OK"), "{t:?}");
}

#[test]
fn the_back_key_leaves_a_playing_video() {
    let mut app = App::stress();
    app.wait_loaded();
    app.use_fake_player();
    app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    app.wait_loaded();
    assert!(app.playback_phase().is_some());
    press(&mut app, 482);
    app.settle(1.0);
    assert!(app.playback_phase().is_none());
}

#[test]
fn the_stop_key_ends_playback() {
    let mut app = App::stress();
    app.wait_loaded();
    app.use_fake_player();
    app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    app.wait_loaded();
    assert!(app.playback_phase().is_some());
    app.media_key(MediaKey::Stop);
    assert!(app.playback_phase().is_none());
}

#[test]
fn media_and_channel_keys_on_the_home_screen_do_nothing_harmful() {
    let mut app = home();
    for k in [
        MediaKey::Play,
        MediaKey::Pause,
        MediaKey::PlayPause,
        MediaKey::Stop,
        MediaKey::Rewind,
        MediaKey::FastForward,
        MediaKey::ChannelUp,
        MediaKey::ChannelDown,
    ] {
        app.media_key(k);
    }
    app.settle(0.5);
    assert!(app.playback_phase().is_none());
}
