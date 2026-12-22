use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Event, KeyName, Mods};
use tv_app::app::App;
use tv_app::device_input::{EventSource, InputRouter};
use tv_app::setup_boot;
#[cfg(feature = "os")]
use tv_core::netfake::FakeBackend;
use tv_core::registry::MemoryCredentials;
use tv_core::remote::{EV_KEY, EvdevDecoder};
use tv_core::setup::fakes::{
    FakeBackend as SetupBackend, FakeNetwork, fake_connectors, fake_specs,
};
use tv_core::setup::{Network, Screen};
use tv_core::sources::Book;
use tv_core::sources::editor::{Row, Stage};

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Vec<Event>>>);

impl EventSource for Fake {
    fn drain(&self) -> Vec<Event> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

const BACKSPACE: char = '\u{8}';

fn code_of(c: char) -> u16 {
    match c {
        BACKSPACE => 14,
        ' ' => 57,
        '-' => 12,
        '.' => 52,
        '0' => 11,
        '1'..='9' => 2 + (c as u16 - '1' as u16),
        _ => {
            let rows = [("qwertyuiop", 16u16), ("asdfghjkl", 30), ("zxcvbnm", 44)];
            for (row, first) in rows {
                if let Some(i) = row.find(c.to_ascii_lowercase()) {
                    return first + i as u16;
                }
            }
            panic!("no key for {c:?}")
        }
    }
}

struct Typist {
    fake: Fake,
    router: InputRouter,
    dec: EvdevDecoder,
    clock: f32,
}

impl Typist {
    fn new() -> Typist {
        let fake = Fake::default();
        let mut router = InputRouter::new(Some(Box::new(fake.clone())));
        router.window_focus(true);
        Typist {
            fake,
            router,
            dec: EvdevDecoder::new(),
            clock: 10.0,
        }
    }

    fn flush(&mut self, app: &mut App) {
        self.clock += 0.01;
        for e in self.router.poll(self.clock) {
            app.input(e);
        }
        self.router.end_turn();
    }

    fn key(&mut self, app: &mut App, c: char, repeat: bool) {
        let code = code_of(c);
        let shift = c.is_ascii_uppercase();
        if shift {
            self.fake
                .0
                .borrow_mut()
                .extend(self.dec.feed(EV_KEY, 42, 1));
        }
        let mods = Mods {
            shift,
            ..Mods::default()
        };
        let (name, text) = match c {
            BACKSPACE => (KeyName::Backspace, None),
            ' ' => (KeyName::Space, Some(" ".to_string())),
            _ => (KeyName::Char(c.to_ascii_lowercase()), Some(c.to_string())),
        };
        self.fake
            .0
            .borrow_mut()
            .extend(self.dec.feed(EV_KEY, code, if repeat { 2 } else { 1 }));
        for e in self
            .router
            .window_keyboard(name, true, repeat, mods, text.as_deref(), self.clock)
        {
            app.input(e);
        }
        self.flush(app);
        self.fake
            .0
            .borrow_mut()
            .extend(self.dec.feed(EV_KEY, code, 0));
        for e in self
            .router
            .window_keyboard(name, false, false, mods, None, self.clock)
        {
            app.input(e);
        }
        if shift {
            self.fake
                .0
                .borrow_mut()
                .extend(self.dec.feed(EV_KEY, 42, 0));
        }
        self.flush(app);
        self.clock += 0.5;
    }

    fn type_str(&mut self, app: &mut App, s: &str) {
        for c in s.chars() {
            self.key(app, c, false);
        }
    }
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-owner-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn focus_row(a: &mut App, target: usize) {
    for _ in 0..100 {
        let now = a.focused().unwrap().0;
        if now == target {
            return;
        }
        a.press(if now < target { Key::Down } else { Key::Up });
    }
    panic!("could not reach settings row {target}");
}

fn goto(a: &mut App, row: Row) {
    for _ in 0..60 {
        let ed = a.sources_editor().unwrap();
        let at = ed.rows().iter().position(|r| r.row == row).unwrap();
        let now = ed.selected();
        if at == now {
            return;
        }
        a.press(if at > now { Key::Down } else { Key::Up });
    }
    panic!("could not reach {row:?}");
}

fn sources_app(dir: &Path) -> App {
    let creds = Arc::new(MemoryCredentials::default());
    let mut a = App::stress();
    a.book = Book::on_disk(dir.to_path_buf(), creds);
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    let add_row = a.settings_provider_rows() - 1;
    focus_row(&mut a, add_row);
    a.press(Key::Select);
    assert!(a.in_sources());
    let at = a
        .sources_editor()
        .unwrap()
        .types()
        .iter()
        .position(|t| t.kind == "jellyfin")
        .unwrap();
    for _ in 0..at + 1 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    assert!(matches!(a.sources_stage(), Some(Stage::Form { .. })));
    a
}

fn sources_field_after(keys: &str, field: &'static str) -> String {
    let dir = temp("sources");
    let mut a = sources_app(&dir);
    goto(&mut a, Row::Field(field));
    a.press(Key::Select);
    assert!(matches!(a.sources_stage(), Some(Stage::Keyboard { .. })));
    let mut t = Typist::new();
    t.type_str(&mut a, keys);
    let text = a
        .sources_editor()
        .unwrap()
        .keyboard()
        .unwrap()
        .text()
        .to_string();
    let _ = std::fs::remove_dir_all(dir);
    text
}

#[test]
fn the_sources_editor_fields_get_one_character_per_press() {
    let table = [
        ("name", "my nas", "my nas"),
        ("name", "abcx\u{8}d", "abcd"),
        ("url", "nas.local", "nas.local"),
        ("url", "a1b2c3", "a1b2c3"),
        (
            "url",
            "hello world hello world hello world",
            "hello world hello world hello world",
        ),
    ];
    for (field, keys, want) in table {
        let base = sources_field_after("", field);
        let got = sources_field_after(keys, field);
        assert_eq!(got, format!("{base}{want}"), "{field} {keys:?}");
    }
}

#[cfg(feature = "os")]
fn pump(a: &mut App) {
    for _ in 0..400 {
        a.step(1.0 / 60.0);
        let n = a.network().unwrap();
        if !n.is_loading() && !n.busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    a.step(1.0 / 60.0);
}

#[cfg(feature = "os")]
fn network_entry(backend: FakeBackend, row: &str) -> App {
    let mut a = App::new();
    a.env.net_backend = Arc::new(backend);
    a.wait_loaded();
    a.open_network();
    pump(&mut a);
    assert!(a.network_mut().unwrap().select_row(row));
    a.press(Key::Select);
    pump(&mut a);
    assert!(a.network().unwrap().in_text_entry());
    a
}

#[cfg(feature = "os")]
#[test]
fn the_hostname_and_wifi_password_get_one_character_per_press() {
    let table = [
        ("Device name", "living-room", "living-room"),
        ("Device name", "kitchenx\u{8}1", "kitchen1"),
    ];
    for (row, keys, want) in table {
        let mut a = network_entry(FakeBackend::pi(), row);
        for _ in 0..20 {
            a.backspace();
        }
        let mut t = Typist::new();
        t.type_str(&mut a, keys);
        assert_eq!(a.network().unwrap().field().unwrap().text(), want, "{row}");
    }
}

#[cfg(feature = "os")]
#[test]
fn a_wifi_password_gets_one_character_per_press() {
    let mut a = App::new();
    a.env.net_backend = Arc::new(FakeBackend::wifi_only());
    a.wait_loaded();
    a.open_network();
    pump(&mut a);
    for title in ["Wi-Fi", "Hollow Oak 5G"] {
        assert!(a.network_mut().unwrap().select_row(title));
        a.press(Key::Select);
        pump(&mut a);
    }
    assert!(a.network().unwrap().in_text_entry());
    let mut t = Typist::new();
    t.type_str(&mut a, "hunter2 pass");
    assert_eq!(a.network().unwrap().field().unwrap().text(), "hunter2 pass");
}

#[test]
fn search_takes_space_backspace_and_a_long_burst_once() {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(1.0);
    a.input(Event::Key {
        key: KeyName::Char('/'),
        down: true,
        mods: Mods::default(),
        repeat: false,
    });
    for _ in 0..40 {
        a.settle(0.1);
    }
    assert_eq!(a.screen_name(), "search");
    let mut t = Typist::new();
    t.type_str(&mut a, "the quick brown fox");
    assert_eq!(a.field_text().as_deref(), Some("the quick brown fox"));
    t.type_str(&mut a, "x\u{8}\u{8}\u{8}\u{8}\u{8}");
    assert_eq!(a.field_text().as_deref(), Some("the quick brown"));
    let burst = "abcdefghijklmnopqrstuvwxyz0123456789".to_string();
    t.type_str(&mut a, &burst);
    assert_eq!(
        a.field_text().as_deref(),
        Some(format!("the quick brown{burst}").as_str())
    );
}

fn wizard() -> (App, PathBuf) {
    let dir = temp("wizard");
    let conns = fake_connectors(
        Arc::new(SetupBackend::new()),
        Arc::new(SetupBackend::new()),
        Arc::new(SetupBackend::new()),
    );
    let net: Arc<dyn Network> = Arc::new(FakeNetwork::wired());
    let runner = setup_boot::runner(net, conns.clone(), dir.clone());
    let factory = setup_boot::factory(fake_specs(), conns, dir.clone());
    let mut app = App::new();
    app.begin_setup(runner, factory);
    let start = std::time::Instant::now();
    while !matches!(app.setup_screen(), Some(Screen::Sources)) {
        assert!(start.elapsed().as_secs() < 20);
        app.step(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(3));
    }
    app.press(Key::Right);
    app.press(Key::Select);
    for _ in 0..10 {
        let ed = app.setup_editor().unwrap();
        if ed.rows()[ed.selected()].row == Row::Field("url") {
            break;
        }
        app.press(Key::Down);
    }
    app.press(Key::Select);
    (app, dir)
}

#[test]
fn the_wizard_and_its_on_screen_keyboard_give_one_character_per_press() {
    let (mut app, dir) = wizard();
    let mut t = Typist::new();
    t.type_str(&mut app, "nas.local");
    assert_eq!(
        app.setup_editor().unwrap().keyboard().unwrap().text(),
        "nas.local"
    );
    let before = app.setup_editor().unwrap().keyboard().unwrap().text().len();
    app.press(Key::Select);
    let after = app.setup_editor().unwrap().keyboard().unwrap().text().len();
    assert_eq!(after, before + 1);
    t.type_str(&mut app, "x");
    assert_eq!(
        app.setup_editor().unwrap().keyboard().unwrap().text().len(),
        after + 1
    );
    let _ = std::fs::remove_dir_all(dir);
}
