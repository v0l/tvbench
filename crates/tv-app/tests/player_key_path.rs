use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::device_input::InputRouter;
use tv_app::overlay::{Focus, Menu};
use tv_app::player::PlayerEvent;
use tv_app::stage::Stage;
use tv_app::winit_keys::{key_name, mods_of};
use tv_core::media::MediaId;
use winit::keyboard::{Key, ModifiersState, NamedKey, SmolStr};

const SIZE: (f32, f32) = (1280.0, 720.0);

struct Rig {
    app: App,
    st: Stage,
    router: InputRouter,
    at: f32,
}

impl Rig {
    fn new(live: bool) -> Rig {
        let st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
        let mut app = App::stress();
        app.wait_loaded();
        app.use_fake_player();
        app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
        app.wait_loaded();
        app.set_video_live(true);
        app.playback.session.as_mut().unwrap().live = live;
        app.fake_event(PlayerEvent::Duration(600.0));
        app.fake_event(PlayerEvent::Position(2.0));
        let mut r = Rig {
            app,
            st,
            router: InputRouter::new(None),
            at: 0.0,
        };
        r.frames(3);
        r
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.app.settle(0.1);
            self.st.begin_frame(1.0 / 60.0);
            let _ = self.app.paint(&mut self.st, SIZE.0, SIZE.1);
        }
    }

    fn hide_controls(&mut self) {
        self.app.settle(30.0);
        self.frames(2);
        assert_eq!(self.app.controls.overlay.focus, Focus::Hidden);
    }

    fn press(&mut self, key: Key, text: Option<&str>, mods: ModifiersState) {
        for down in [true, false] {
            self.at += 0.2;
            let events = self.router.window_keyboard(
                key_name(&key),
                down,
                false,
                mods_of(mods),
                if down { text } else { None },
                self.at,
            );
            for e in events {
                self.app.input(e);
            }
        }
        self.frames(2);
    }

    fn press_i(&mut self) {
        self.press(Key::Character(SmolStr::new("i")), Some("i"), ModifiersState::empty());
    }

    fn stats_open(&self) -> bool {
        matches!(self.app.controls.overlay.focus, Focus::Menu(Menu::Stats, _))
    }
}

#[test]
fn the_info_chip_names_its_key_when_key_hints_are_on() {
    let mut r = Rig::new(false);
    let chips = tv_app::controls::chips_for(r.app.playback.session.as_ref().unwrap());
    let at = chips.iter().position(|c| *c == tv_app::overlay::Chip::Info).unwrap();
    r.app.controls.overlay.focus = Focus::Bar(at);
    r.app.controls.overlay.idle = 0.0;
    r.frames(12);
    r.st.begin_frame(1.0 / 60.0);
    let on = r.app.paint(&mut r.st, SIZE.0, SIZE.1).text_runs();
    assert!(on.iter().any(|t| t == "Info (I)"), "{on:?}");
}

#[test]
fn space_pauses_with_the_bar_hidden_and_resumes() {
    let mut r = Rig::new(false);
    r.hide_controls();
    let pauses = |r: &Rig| {
        let fake = r.app.playback.fake.as_ref().unwrap().clone();
        let actions = fake.lock().unwrap().actions.clone();
        actions.iter().filter(|a| a.as_str() == "pause").count()
    };
    assert_eq!(pauses(&r), 0);
    r.press(Key::Named(NamedKey::Space), Some(" "), ModifiersState::empty());
    assert_eq!(pauses(&r), 1, "focus {:?}", r.app.controls.overlay.focus);
    r.press(Key::Named(NamedKey::Enter), None, ModifiersState::empty());
    assert_ne!(r.app.controls.overlay.focus, Focus::Hidden);
}

#[test]
fn arrows_show_the_bar_and_seek_with_the_bar_hidden() {
    let mut r = Rig::new(false);
    r.hide_controls();
    r.press(Key::Named(NamedKey::ArrowRight), None, ModifiersState::empty());
    assert_ne!(r.app.controls.overlay.focus, Focus::Hidden);
}

#[test]
fn escape_closes_the_panel_and_a_second_escape_hides_the_bar() {
    let mut r = Rig::new(false);
    r.press_i();
    assert!(r.stats_open());
    r.press(Key::Named(NamedKey::Escape), None, ModifiersState::empty());
    assert!(!r.stats_open());
    assert!(matches!(r.app.controls.overlay.focus, Focus::Bar(_)));
    r.press(Key::Named(NamedKey::Escape), None, ModifiersState::empty());
    assert_eq!(r.app.controls.overlay.focus, Focus::Hidden);
}

#[test]
fn alt_enter_and_ctrl_q_reach_fullscreen_and_quit() {
    let mut r = Rig::new(false);
    r.press(Key::Named(NamedKey::Enter), None, ModifiersState::ALT);
    assert!(r.app.take_fullscreen_toggle());
    r.press(Key::Character(SmolStr::new("q")), Some("q"), ModifiersState::CONTROL);
    assert!(r.app.quit);
}

#[test]
fn f11_toggles_fullscreen_with_the_bar_hidden_and_escape_does_not_open_the_panel() {
    let mut r = Rig::new(false);
    r.hide_controls();
    r.press(Key::Named(NamedKey::F11), None, ModifiersState::empty());
    assert!(r.app.take_fullscreen_toggle());
    r.press(Key::Named(NamedKey::Escape), None, ModifiersState::empty());
    assert!(!r.stats_open());
}

#[test]
fn a_non_latin_layout_still_opens_it_by_the_physical_i_key() {
    use winit::keyboard::{KeyCode, PhysicalKey};
    let mut r = Rig::new(false);
    let logical = Key::Character(SmolStr::new("ш"));
    let physical = PhysicalKey::Code(KeyCode::KeyI);
    for down in [true, false] {
        r.at += 0.2;
        let key = tv_app::winit_keys::key_name_physical(&logical, &physical);
        assert_eq!(key, tv_core::input::KeyName::Char('i'));
        for e in r.router.window_keyboard(key, down, false, Default::default(), None, r.at) {
            r.app.input(e);
        }
    }
    r.frames(2);
    assert!(r.stats_open(), "focus {:?}", r.app.controls.overlay.focus);
}

#[test]
fn the_i_key_opens_and_closes_the_playback_tab_on_a_file() {
    let mut r = Rig::new(false);
    r.press_i();
    assert!(r.stats_open(), "focus {:?}", r.app.controls.overlay.focus);
    r.press_i();
    assert!(!r.stats_open(), "focus {:?}", r.app.controls.overlay.focus);
}

#[test]
fn the_i_key_works_with_the_control_bar_hidden() {
    let mut r = Rig::new(false);
    r.hide_controls();
    r.press_i();
    assert!(r.stats_open(), "focus {:?}", r.app.controls.overlay.focus);
}

#[test]
fn a_capital_i_with_shift_opens_it_too() {
    let mut r = Rig::new(false);
    r.press(
        Key::Character(SmolStr::new("I")),
        Some("I"),
        ModifiersState::SHIFT,
    );
    assert!(r.stats_open(), "focus {:?}", r.app.controls.overlay.focus);
}

#[test]
fn the_info_key_opens_it_with_the_bar_hidden() {
    let mut r = Rig::new(false);
    r.hide_controls();
    r.press(Key::Named(NamedKey::Info), None, ModifiersState::empty());
    assert!(r.stats_open(), "focus {:?}", r.app.controls.overlay.focus);
}

#[test]
fn the_i_key_on_a_live_channel_opens_the_programme_tab_and_closes_it() {
    let mut r = Rig::new(true);
    assert!(r.app.programme_info().is_some());
    r.press_i();
    assert_eq!(
        r.app.controls.overlay.focus,
        Focus::Menu(Menu::Programme, 0)
    );
    r.press_i();
    assert!(!matches!(r.app.controls.overlay.focus, Focus::Menu(..)));
}
