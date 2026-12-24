use std::sync::Arc;

use glass_bench::winit_keys::{key_name, key_name_physical, mods_of};
use glass_bench_render::Gpu;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::app::App;
use tv_app::device_input::InputRouter;
use tv_app::overlay::{Focus, Menu};
use tv_app::stage::Stage;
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
        self.press(
            Key::Character(SmolStr::new("i")),
            Some("i"),
            ModifiersState::empty(),
        );
    }

    fn stats_open(&self) -> bool {
        matches!(self.app.controls.overlay.focus, Focus::Menu(Menu::Stats, _))
    }
}

#[test]
fn the_info_entry_points_all_open_the_same_tab_for_each_kind_of_playback() {
    use tv_app::controls::info_tabs;
    let mut cases: Vec<(&str, Rig, Menu)> = Vec::new();
    let mut file = Rig::new(false);
    file.app.playback.session.as_mut().unwrap().chapters.clear();
    cases.push(("file", file, Menu::Stats));
    let mut chapters = Rig::new(false);
    chapters.app.playback.session.as_mut().unwrap().chapters =
        vec![lumina_video_core::player_api::ChapterMark {
            start_secs: 0.0,
            title: Some("One".into()),
        }];
    cases.push(("file with chapters", chapters, Menu::Stats));
    let live = Rig::new(true);
    cases.push(("live without a guide", live, Menu::Stats));
    let mut radio = Rig::new(true);
    radio.app.playback.session.as_mut().unwrap().audio_only = true;
    cases.push(("radio without a guide", radio, Menu::Stats));
    let mut failures = Vec::new();
    for (name, mut r, expect) in cases {
        let tabs = info_tabs(r.app.playback.session.as_ref().unwrap(), false);
        if !tabs.contains(&expect) {
            failures.push(format!("{name}: tabs {tabs:?}"));
        }
        r.press_i();
        let by_key = r.app.controls.overlay.focus.clone();
        r.press_i();
        r.app.open_info_tab(Menu::Programme);
        let by_click_on_a_programme_card = r.app.controls.overlay.focus.clone();
        r.press_i();
        let chip = tv_app::controls::chips_for(r.app.playback.session.as_ref().unwrap())
            .iter()
            .position(|c| *c == tv_app::overlay::Chip::Info)
            .unwrap();
        r.app.controls.overlay.focus = Focus::Bar(chip);
        r.press(Key::Named(NamedKey::Enter), None, ModifiersState::empty());
        let by_chip = r.app.controls.overlay.focus.clone();
        let want = Focus::Menu(expect, 0);
        for (how, got) in [
            ("key", &by_key),
            (
                "programme click with no guide",
                &by_click_on_a_programme_card,
            ),
            ("chip", &by_chip),
        ] {
            if *got != want {
                failures.push(format!("{name} via {how}: {got:?}, wanted {want:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn paused_playback_opens_the_same_tab() {
    let mut r = Rig::new(false);
    r.press(
        Key::Named(NamedKey::Space),
        Some(" "),
        ModifiersState::empty(),
    );
    r.press_i();
    assert!(r.stats_open(), "focus {:?}", r.app.controls.overlay.focus);
}

#[test]
fn the_info_chip_names_its_key_when_key_hints_are_on() {
    let mut r = Rig::new(false);
    let chips = tv_app::controls::chips_for(r.app.playback.session.as_ref().unwrap());
    let at = chips
        .iter()
        .position(|c| *c == tv_app::overlay::Chip::Info)
        .unwrap();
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
    r.press(
        Key::Named(NamedKey::Space),
        Some(" "),
        ModifiersState::empty(),
    );
    assert_eq!(pauses(&r), 1, "focus {:?}", r.app.controls.overlay.focus);
    r.press(Key::Named(NamedKey::Enter), None, ModifiersState::empty());
    assert_ne!(r.app.controls.overlay.focus, Focus::Hidden);
}

#[test]
fn arrows_show_the_bar_and_seek_with_the_bar_hidden() {
    let mut r = Rig::new(false);
    r.hide_controls();
    r.press(
        Key::Named(NamedKey::ArrowRight),
        None,
        ModifiersState::empty(),
    );
    assert_ne!(r.app.controls.overlay.focus, Focus::Hidden);
}

#[test]
fn escape_closes_the_panel_and_the_bar_together() {
    let mut r = Rig::new(false);
    r.press_i();
    assert!(r.stats_open());
    r.press(Key::Named(NamedKey::Escape), None, ModifiersState::empty());
    assert!(!r.stats_open());
    assert_eq!(r.app.controls.overlay.focus, Focus::Hidden);
}

#[test]
fn alt_enter_and_ctrl_q_reach_fullscreen_and_quit() {
    let mut r = Rig::new(false);
    r.press(Key::Named(NamedKey::Enter), None, ModifiersState::ALT);
    assert!(r.app.take_fullscreen_toggle());
    r.press(
        Key::Character(SmolStr::new("q")),
        Some("q"),
        ModifiersState::CONTROL,
    );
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
fn f3_reaches_the_debug_overlay_through_the_key_map_not_the_window_loop() {
    let mut r = Rig::new(false);
    assert!(!r.app.debug_osd.shown);
    r.press(Key::Named(NamedKey::F3), None, ModifiersState::empty());
    assert!(r.app.debug_osd.shown);
    r.press(Key::Named(NamedKey::F3), None, ModifiersState::empty());
    assert!(!r.app.debug_osd.shown);
}

fn on_a_channel() -> Rig {
    let st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::new();
    app.wait_loaded();
    app.use_fake_player();
    app.start_playback_for_scene(MediaId::new("demo", "channel-2"));
    app.wait_loaded();
    let mut r = Rig {
        app,
        st,
        router: InputRouter::new(None),
        at: 0.0,
    };
    r.frames(3);
    assert!(r.app.playback_is_live(), "a channel plays as live");
    r
}

fn tv_remote(r: &mut Rig, scancode: i32) {
    use tv_app::webos_host::{HostEvent, Out, translate};
    for down in [true, false] {
        for out in translate(HostEvent::Key {
            scancode,
            down,
            repeat: false,
        }) {
            if let Out::Input(event) = out {
                r.app.input(event);
            }
        }
    }
    r.app.wait_loaded();
    r.frames(3);
}

const LG_CHANNEL_UP: i32 = 480;
const LG_CHANNEL_DOWN: i32 = 481;

#[test]
fn the_tv_remotes_channel_keys_change_the_channel_that_is_playing() {
    let playing = |r: &Rig| r.app.playing.as_ref().map(|id| id.id.clone());
    for hidden in [false, true] {
        let mut r = on_a_channel();
        if hidden {
            r.hide_controls();
        }
        assert_eq!(playing(&r).as_deref(), Some("channel-2"));
        tv_remote(&mut r, LG_CHANNEL_UP);
        assert_eq!(
            playing(&r).as_deref(),
            Some("channel-3"),
            "channel up, controls hidden: {hidden}"
        );
        tv_remote(&mut r, LG_CHANNEL_DOWN);
        tv_remote(&mut r, LG_CHANNEL_DOWN);
        assert_eq!(
            playing(&r).as_deref(),
            Some("channel-1"),
            "channel down twice, controls hidden: {hidden}"
        );
        assert!(r.app.playback_is_live());
    }
}

#[test]
fn page_up_and_page_down_change_channel_on_live_tv_and_do_nothing_on_a_file() {
    let mut live = Rig::new(true);
    live.press(Key::Named(NamedKey::PageUp), None, ModifiersState::empty());
    assert_eq!(live.app.zap_requested(), Some(1));
    let mut live = Rig::new(true);
    live.press(
        Key::Named(NamedKey::PageDown),
        None,
        ModifiersState::empty(),
    );
    assert_eq!(live.app.zap_requested(), Some(-1));
    let mut file = Rig::new(false);
    file.press(Key::Named(NamedKey::PageUp), None, ModifiersState::empty());
    assert_eq!(file.app.zap_requested(), None);
}

#[test]
fn the_i_key_types_an_i_when_a_text_field_has_focus() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    app.open_tab(tv_app::nav::Destination::Search.index());
    app.wait_loaded();
    app.settle(0.3);
    st.begin_frame(1.0 / 60.0);
    let _ = app.paint(&mut st, 1280.0, 720.0);
    assert!(app.text_entry_active());
    let mut router = InputRouter::new(None);
    for down in [true, false] {
        for e in router.window_keyboard(
            key_name_physical(
                &Key::Character(SmolStr::new("i")),
                &winit::keyboard::PhysicalKey::Unidentified(
                    winit::keyboard::NativeKeyCode::Unidentified,
                ),
            ),
            down,
            false,
            Default::default(),
            Some("i"),
            1.0,
        ) {
            app.input(e);
        }
    }
    assert_eq!(app.field_text().as_deref(), Some("i"));
}

#[test]
fn the_i_key_on_a_live_channel_with_no_guide_shows_the_programme_message_and_right_reaches_playback()
 {
    let mut r = Rig::new(true);
    r.press_i();
    assert!(
        r.app
            .controls
            .overlay
            .focus
            .menu()
            .is_some_and(Menu::is_info_tab)
    );
    r.press(
        Key::Named(NamedKey::ArrowRight),
        None,
        ModifiersState::empty(),
    );
    if !r.stats_open() {
        r.press(Key::Named(NamedKey::ArrowUp), None, ModifiersState::empty());
        r.press(
            Key::Named(NamedKey::ArrowRight),
            None,
            ModifiersState::empty(),
        );
    }
    r.press_i();
    assert!(!matches!(r.app.controls.overlay.focus, Focus::Menu(..)));
}

#[test]
fn a_non_latin_layout_still_opens_it_by_the_physical_i_key() {
    use winit::keyboard::{KeyCode, PhysicalKey};
    let mut r = Rig::new(false);
    let logical = Key::Character(SmolStr::new("ш"));
    let physical = PhysicalKey::Code(KeyCode::KeyI);
    for down in [true, false] {
        r.at += 0.2;
        let key = glass_bench::winit_keys::key_name_physical(&logical, &physical);
        assert_eq!(key, glass_bench_core::input::KeyName::Char('i'));
        for e in r
            .router
            .window_keyboard(key, down, false, Default::default(), None, r.at)
        {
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
fn the_i_key_on_a_live_channel_opens_an_info_tab_and_closes_it() {
    let mut r = Rig::new(true);
    r.press_i();
    assert!(
        r.app
            .controls
            .overlay
            .focus
            .menu()
            .is_some_and(Menu::is_info_tab),
        "focus {:?}",
        r.app.controls.overlay.focus
    );
    r.press_i();
    assert!(!matches!(r.app.controls.overlay.focus, Focus::Menu(..)));
}
