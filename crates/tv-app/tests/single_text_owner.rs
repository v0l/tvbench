use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use glass_bench_core::input::{Event, Ime, KeyName, Mods};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::device_input::{
    EventSource, InputRouter, Owner, OwnerFacts, devices_wanted, keyboard_owner,
};
use tv_app::stage::Stage;
use tv_core::remote::{EV_KEY, EvdevDecoder};

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Vec<Event>>>);

impl EventSource for Fake {
    fn drain(&self) -> Vec<Event> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

const KEY_A: u16 = 30;
const KEY_B: u16 = 48;
const KEY_SPACE: u16 = 57;
const KEY_LSHIFT: u16 = 42;

struct Rig {
    app: App,
    router: InputRouter,
    fake: Fake,
    decoders: Vec<EvdevDecoder>,
    clock: f32,
}

impl Rig {
    fn new(devices: usize) -> Rig {
        let mut app = App::new();
        app.wait_loaded();
        app.settle(1.0);
        let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
        for _ in 0..4 {
            app.settle(0.3);
            st.begin_frame(1.0 / 60.0);
            let _ = app.paint(&mut st, 1920.0, 1080.0);
            app.step(1.0 / 60.0);
        }
        app.input(Event::Key {
            key: KeyName::Char('/'),
            down: true,
            mods: Mods::default(),
            repeat: false,
        });
        for _ in 0..40 {
            app.settle(0.1);
            st.begin_frame(1.0 / 60.0);
            let _ = app.paint(&mut st, 1920.0, 1080.0);
            app.step(1.0 / 60.0);
        }
        assert_eq!(app.screen_name(), "search");
        let fake = Fake::default();
        let mut router = InputRouter::new(Some(Box::new(fake.clone())));
        router.window_focus(true);
        Rig {
            app,
            router,
            fake,
            decoders: (0..devices).map(|_| EvdevDecoder::new()).collect(),
            clock: 10.0,
        }
    }

    fn text(&self) -> String {
        self.app.field_text().unwrap_or_default()
    }

    fn device(&mut self, dev: usize, code: u16, value: i32) {
        let evs = self.decoders[dev].feed(EV_KEY, code, value);
        self.fake.0.borrow_mut().extend(evs);
    }

    fn window(&mut self, key: KeyName, down: bool, repeat: bool, mods: Mods, text: Option<&str>) {
        let evs = self
            .router
            .window_keyboard(key, down, repeat, mods, text, self.clock);
        for e in evs {
            self.app.input(e);
        }
    }

    fn flush(&mut self) {
        self.clock += 0.01;
        for e in self.router.poll(self.clock) {
            self.app.input(e);
        }
        self.router.end_turn();
    }

    fn tap(&mut self, dev: usize, code: u16, key: KeyName, text: &str, shift: bool) {
        let mods = Mods {
            shift,
            ..Mods::default()
        };
        self.device(dev, code, 1);
        self.window(key, true, false, mods, Some(text));
        self.flush();
        self.device(dev, code, 0);
        self.window(key, false, false, mods, None);
        self.flush();
        self.clock += 0.5;
    }
}

#[test]
fn a_press_seen_by_window_and_device_types_one_letter() {
    let mut r = Rig::new(1);
    r.tap(0, KEY_A, KeyName::Char('a'), "a", false);
    assert_eq!(r.text(), "a");
}

#[test]
fn shifted_letter_types_one_capital() {
    let mut r = Rig::new(1);
    r.device(0, KEY_LSHIFT, 1);
    r.tap(0, KEY_A, KeyName::Char('a'), "A", true);
    assert_eq!(r.text(), "A");
}

#[test]
fn space_types_one_space() {
    let mut r = Rig::new(1);
    r.tap(0, KEY_A, KeyName::Char('a'), "a", false);
    r.tap(0, KEY_SPACE, KeyName::Space, " ", false);
    r.tap(0, KEY_B, KeyName::Char('b'), "b", false);
    assert_eq!(r.text(), "a b");
}

#[test]
fn a_held_key_repeats_from_the_window_only() {
    let mut r = Rig::new(1);
    r.device(0, KEY_A, 1);
    r.window(KeyName::Char('a'), true, false, Mods::default(), Some("a"));
    r.flush();
    for _ in 0..3 {
        r.clock += 0.03;
        r.device(0, KEY_A, 2);
        r.window(KeyName::Char('a'), true, true, Mods::default(), Some("a"));
        r.flush();
    }
    assert_eq!(r.text(), "aaaa");
}

#[test]
fn two_keyboards_pressed_in_turn_keep_both_letters() {
    let mut r = Rig::new(2);
    r.tap(0, KEY_A, KeyName::Char('a'), "a", false);
    r.tap(1, KEY_B, KeyName::Char('b'), "b", false);
    r.tap(1, KEY_A, KeyName::Char('a'), "a", false);
    assert_eq!(r.text(), "aba");
}

#[test]
fn an_unfocused_window_hands_typing_to_the_device() {
    let mut r = Rig::new(1);
    r.router.window_focus(false);
    r.device(0, KEY_A, 1);
    r.flush();
    assert_eq!(r.text(), "a");
}

#[test]
fn an_ime_commit_of_the_same_text_does_not_insert_twice() {
    let mut r = Rig::new(1);
    r.window(KeyName::Char('a'), true, false, Mods::default(), Some("a"));
    if r.router.ime_commit("a") {
        r.app.input(Event::Ime(Ime::Commit("a".into())));
    }
    r.router.end_turn();
    assert_eq!(r.text(), "a");
    if r.router.ime_commit("日本") {
        r.app.input(Event::Ime(Ime::Commit("日本".into())));
    }
    assert_eq!(r.text(), "a日本");
}

#[test]
fn typing_hello_world_through_both_paths_reads_once() {
    let mut r = Rig::new(1);
    let codes: [(u16, char); 10] = [
        (35, 'h'),
        (18, 'e'),
        (38, 'l'),
        (38, 'l'),
        (24, 'o'),
        (17, 'w'),
        (24, 'o'),
        (19, 'r'),
        (38, 'l'),
        (32, 'd'),
    ];
    for (i, (code, c)) in codes.iter().enumerate() {
        if i == 5 {
            r.tap(0, KEY_SPACE, KeyName::Space, " ", false);
        }
        r.tap(0, *code, KeyName::Char(*c), &c.to_string(), false);
    }
    assert_eq!(r.text(), "hello world");
}

#[test]
fn ownership_table() {
    let f = |has_devices, direct_display, window_focused, window_keys_seen| OwnerFacts {
        has_devices,
        direct_display,
        window_focused,
        window_keys_seen,
    };
    let table = [
        (
            "cage kiosk focused",
            f(true, false, true, true),
            Owner::Window,
        ),
        (
            "cage kiosk focus gained, no keys yet",
            f(true, false, true, false),
            Owner::Window,
        ),
        (
            "cage kiosk unfocused",
            f(true, false, false, false),
            Owner::Device,
        ),
        ("direct display", f(true, true, false, false), Owner::Device),
        (
            "direct display with stray window facts",
            f(true, true, true, true),
            Owner::Device,
        ),
        ("desktop window", f(false, false, true, true), Owner::Window),
        (
            "desktop window unfocused",
            f(false, false, false, false),
            Owner::Window,
        ),
        (
            "keyboard attached after start, window focused",
            f(true, false, true, true),
            Owner::Window,
        ),
    ];
    for (name, facts, want) in table {
        assert_eq!(keyboard_owner(facts), want, "{name}");
    }
    assert!(devices_wanted(true, false));
}
