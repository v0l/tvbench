use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use tv_app::app::App;
use tv_app::device_input::{EventSource, InputRouter};
use tv_app::setup_boot;
use tv_core::focus::Key;
use tv_core::input::{Event, KeyName, Mods};
use tv_core::remote::{EV_KEY, EvdevDecoder};
use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_specs};
use tv_core::setup::{Network, Screen};
use tv_core::sources::editor::Row;

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Vec<Event>>>);

impl EventSource for Fake {
    fn drain(&self) -> Vec<Event> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

fn type_both_paths(app: &mut App, text: &str) {
    let fake = Fake::default();
    let mut router = InputRouter::new(Some(Box::new(fake.clone())));
    router.window_focus(true);
    let mut dec = EvdevDecoder::new();
    let table: [(char, u16); 3] = [('d', 32), ('e', 18), ('3', 4)];
    let mut clock = 10.0;
    for c in text.chars() {
        let code = table.iter().find(|(k, _)| *k == c).unwrap().1;
        fake.0.borrow_mut().extend(dec.feed(EV_KEY, code, 1));
        for e in router.window_keyboard(
            KeyName::Char(c),
            true,
            false,
            Mods::default(),
            Some(&c.to_string()),
            clock,
        ) {
            app.input(e);
        }
        clock += 0.01;
        for e in router.poll(clock) {
            app.input(e);
        }
        router.end_turn();
        fake.0.borrow_mut().extend(dec.feed(EV_KEY, code, 0));
        clock += 0.5;
        for e in router.poll(clock) {
            app.input(e);
        }
    }
}

#[test]
fn the_setup_wizard_address_field_gets_one_letter_per_press() {
    let dir = std::env::temp_dir().join(format!("tvb-owner-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let conns = fake_connectors(
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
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
        std::thread::sleep(std::time::Duration::from_millis(3));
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
    type_both_paths(&mut app, "de3");
    let kb = app.setup_editor().unwrap().keyboard().unwrap();
    assert_eq!(kb.text(), "de3");
    let _ = std::fs::remove_dir_all(dir);
}
