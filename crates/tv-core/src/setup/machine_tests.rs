use super::fakes::{FAKE_TOKEN, FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs};
#[cfg(feature = "os")]
use super::machine::LINK_GRACE_SECS;
use super::machine::{Action, Effect, Event, Reply, Screen, Setup};
use super::runner::Connectors;
use super::{QuickConnectState, Runner};
use crate::focus::Key;
use crate::registry::{Config, MemoryCredentials};
use crate::sources::editor::{PickItem, Row, Stage, Task, run_effect};
use crate::sources::{Book, Found};
use std::sync::Arc;

struct Rig {
    setup: Setup,
    conns: Connectors,
    book: Book,
    jelly: Arc<FakeBackend>,
    token: Arc<FakeBackend>,
}

impl Rig {
    fn new(found: Vec<Found>) -> Rig {
        let jelly = Arc::new(FakeBackend::new().with_found(found));
        let token = Arc::new(FakeBackend::new());
        let plain = Arc::new(FakeBackend::new());
        let conns = fake_connectors(jelly.clone(), token.clone(), plain);
        let creds = Arc::new(MemoryCredentials::default());
        let book = Book::in_memory(Config::default(), creds);
        let (c, b) = (conns.clone(), book.clone());
        let setup = Setup::new(Arc::new(move || {
            crate::sources::Editor::add(fake_specs(), c.clone(), b.clone())
        }));
        Rig {
            setup,
            conns,
            book,
            jelly,
            token,
        }
    }

    fn boot(&mut self) -> Vec<Effect> {
        self.setup.handle(Event::Boot { has_ethernet: true })
    }

    fn run(&mut self, fx: Vec<Effect>) {
        for e in fx {
            if let Action::Source(generation, eff) = e.action {
                let reply = run_effect(&self.conns, &eff);
                let more = self.setup.handle(Event::Reply {
                    id: e.id,
                    reply: Reply::Source(generation, reply),
                });
                self.run(more);
            }
        }
    }

    fn back(&mut self) {
        let fx = self.setup.handle(Event::Back);
        self.run(fx);
    }

    fn key(&mut self, k: Key) {
        let fx = self.setup.handle(Event::Key(k));
        self.run(fx);
    }

    fn keys(&mut self, ks: &[Key]) {
        for k in ks {
            self.key(*k);
        }
    }

    fn tick(&mut self, dt: f32) {
        let fx = self.setup.handle(Event::Tick(dt));
        self.run(fx);
    }

    fn ed(&self) -> &crate::sources::Editor {
        self.setup.editor().expect("an editor")
    }

    fn items(&self) -> Vec<PickItem> {
        self.ed().pick_items()
    }

    fn go_to_row(&mut self, row: Row) {
        let at = self.ed().rows().iter().position(|r| r.row == row).unwrap();
        let fx = self.setup.handle(Event::Highlight(at));
        self.run(fx);
    }

    fn type_into(&mut self, field: &'static str, text: &str) {
        self.go_to_row(Row::Field(field));
        self.key(Key::Select);
        for c in text.chars() {
            self.setup.handle(Event::Text(c));
        }
        let fx = self.setup.handle(Event::Submit);
        self.run(fx);
    }

    fn saved(&self) -> Vec<crate::registry::ProviderEntry> {
        self.book.config().unwrap().providers
    }
}

fn found() -> Vec<Found> {
    vec![fake_found("Living room", "http://192.168.1.20:8096")]
}

fn one(fx: Vec<Effect>) -> Effect {
    assert_eq!(fx.len(), 1, "{fx:?}");
    fx.into_iter().next().unwrap()
}

#[cfg(feature = "os")]
fn reply(s: &mut Setup, fx: &Effect, r: Reply) -> Vec<Effect> {
    s.handle(Event::Reply {
        id: fx.id,
        reply: r,
    })
}

fn is_detect(e: &Effect) -> bool {
    matches!(&e.action, Action::Source(_, eff) if matches!(eff.task, Task::Detect))
}

fn reply_detect(rig: &mut Rig, fx: &Effect, found: Vec<Found>) {
    let Action::Source(generation, _) = &fx.action else {
        panic!("not a source effect")
    };
    let more = rig.setup.handle(Event::Reply {
        id: fx.id,
        reply: Reply::Source(
            *generation,
            crate::sources::editor::Reply::Detected(Ok(found)),
        ),
    });
    assert!(more.is_empty());
}

#[cfg(feature = "os")]
fn boot_without_cable(s: &mut Setup) -> Effect {
    assert!(
        s.handle(Event::Boot {
            has_ethernet: false
        })
        .is_empty()
    );
    assert!(matches!(s.screen, Screen::Starting));
    one(s.handle(Event::Tick(LINK_GRACE_SECS)))
}

fn link(s: &mut Setup, has_ethernet: bool) -> Vec<Effect> {
    s.handle(Event::LinkChanged { has_ethernet })
}

#[cfg(feature = "os")]
fn wifi_rig() -> Rig {
    Rig::new(found())
}

fn press(s: &mut Setup, keys: &[Key]) -> Vec<Effect> {
    let mut out = Vec::new();
    for k in keys {
        out.extend(s.handle(Event::Key(*k)));
    }
    out
}

#[cfg(feature = "os")]
fn type_text(s: &mut Setup, text: &str) {
    for c in text.chars() {
        s.handle(Event::Text(c));
    }
}

#[cfg(feature = "os")]
fn done_key(s: &mut Setup) -> Vec<Effect> {
    let mut out = Vec::new();
    out.extend(press(
        s,
        &[Key::Down, Key::Down, Key::Down, Key::Down, Key::Down],
    ));
    for _ in 0..4 {
        out.extend(press(s, &[Key::Right]));
    }
    out.extend(press(s, &[Key::Select]));
    out
}

#[cfg(not(feature = "os"))]
#[test]
fn without_the_os_feature_no_path_ever_enters_a_wifi_step() {
    let mut rig = Rig::new(found());
    let fx = rig.setup.handle(Event::Boot {
        has_ethernet: false,
    });
    assert!(fx.is_empty());
    assert!(matches!(rig.setup.screen, Screen::NoNetwork { .. }));
    for has_ethernet in [false, false] {
        rig.setup.handle(Event::LinkChanged { has_ethernet });
        assert!(matches!(rig.setup.screen, Screen::NoNetwork { .. }));
    }
    for _ in 0..20 {
        rig.setup.handle(Event::Tick(1.0));
        assert!(matches!(rig.setup.screen, Screen::NoNetwork { .. }));
    }
    assert!(rig.setup.keyboard().is_none());
}

#[cfg(not(feature = "os"))]
mod without_os {
    use super::*;

    fn no_link(rig: &mut Rig) {
        let fx = rig.setup.handle(Event::Boot {
            has_ethernet: false,
        });
        assert!(fx.is_empty());
    }

    #[test]
    fn no_link_shows_the_message_screen_and_never_a_wifi_step() {
        let mut rig = Rig::new(Vec::new());
        no_link(&mut rig);
        assert!(matches!(rig.setup.screen, Screen::NoNetwork { .. }));
        for _ in 0..20 {
            assert!(rig.setup.handle(Event::Tick(1.0)).is_empty());
        }
        assert!(matches!(rig.setup.screen, Screen::NoNetwork { .. }));
        assert!(rig.setup.keyboard().is_none());
    }

    #[test]
    fn an_online_network_goes_straight_to_sources() {
        let mut rig = Rig::new(Vec::new());
        rig.boot();
        assert!(matches!(rig.setup.screen, Screen::Sources));
    }

    #[test]
    fn retry_checks_the_link_and_continues_when_it_is_up() {
        let mut rig = Rig::new(Vec::new());
        no_link(&mut rig);
        let fx = one(rig.setup.handle(Event::Key(Key::Select)));
        assert!(matches!(fx.action, Action::CheckLink));
        let still_down = rig.setup.handle(Event::Reply {
            id: fx.id,
            reply: Reply::Linked(false),
        });
        assert!(still_down.is_empty());
        assert!(matches!(rig.setup.screen, Screen::NoNetwork { .. }));
        let fx = one(rig.setup.handle(Event::Key(Key::Select)));
        rig.setup.handle(Event::Reply {
            id: fx.id,
            reply: Reply::Linked(true),
        });
        assert!(matches!(rig.setup.screen, Screen::Sources));
    }

    #[test]
    fn back_leaves_the_message_for_sources() {
        let mut rig = Rig::new(Vec::new());
        no_link(&mut rig);
        rig.setup.handle(Event::Back);
        assert!(matches!(rig.setup.screen, Screen::Sources));
    }
}

#[test]
fn a_cable_goes_straight_to_the_source_grid_and_detection_starts_for_kinds_that_can_detect() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    assert!(matches!(rig.setup.screen, Screen::Sources));
    let e = one(fx);
    assert!(is_detect(&e));
    assert!(rig.ed().is_picking());
}

#[test]
fn the_grid_lists_detected_servers_first_then_a_card_per_backend_then_skip() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], found());
    assert_eq!(
        rig.items(),
        [
            PickItem::Detected(0),
            PickItem::Address,
            PickItem::Type(0),
            PickItem::Type(1),
            PickItem::Type(2),
            PickItem::Skip
        ]
    );
    let d = &rig.ed().detected()[0];
    assert_eq!(d.kind_title, "Fake Jellyfin");
    assert_eq!(d.icon, "jellyfin");
    assert_eq!(d.found.label, "Living room");
}

#[test]
fn a_detected_server_skips_the_address_step_and_signs_in_by_quick_connect_then_saves() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], found());
    rig.key(Key::Left);
    rig.key(Key::Select);
    let Stage::QuickConnect { code, .. } = &rig.ed().stage else {
        panic!("{:?}", rig.ed().stage)
    };
    assert_eq!(code.as_deref(), Some("482913"));
    assert_eq!(
        rig.ed().values.get("url").map(String::as_str),
        Some("http://192.168.1.20:8096")
    );
    rig.tick(2.0);
    rig.tick(2.0);
    assert!(matches!(rig.setup.screen, Screen::AddAnother { .. }));
    let saved = rig.saved();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].kind, "fakejelly");
    assert_eq!(saved[0].url.as_deref(), Some("http://192.168.1.20:8096"));
    assert!(saved[0].credentials.is_some());
    assert!(
        rig.jelly
            .calls
            .lock()
            .unwrap()
            .contains(&"qc_finish".to_string())
    );
}

#[test]
fn a_detected_server_whose_quick_connect_is_off_asks_for_the_user_name_with_the_reason() {
    let mut rig = Rig::new(found());
    let jelly = Arc::new(FakeBackend {
        quick_connect: false,
        ..FakeBackend::new().with_found(found())
    });
    rig.conns[0].1 = jelly;
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], found());
    rig.key(Key::Left);
    rig.key(Key::Select);
    let Stage::Keyboard { key, notice, .. } = &rig.ed().stage else {
        panic!("{:?}", rig.ed().stage)
    };
    assert_eq!(*key, "username");
    assert!(notice.as_deref().unwrap().contains("switched off"));
    for c in "ada".chars() {
        rig.setup.handle(Event::Text(c));
    }
    let fx = rig.setup.handle(Event::Submit);
    rig.run(fx);
    for c in "pw".chars() {
        rig.setup.handle(Event::Text(c));
    }
    let fx = rig.setup.handle(Event::Submit);
    rig.run(fx);
    assert!(matches!(rig.setup.screen, Screen::AddAnother { .. }));
    assert_eq!(rig.saved().len(), 1);
}

#[test]
fn a_card_without_detection_opens_its_form() {
    let mut rig = Rig::new(vec![]);
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], vec![]);
    rig.keys(&[Key::Right, Key::Right, Key::Select]);
    assert!(matches!(rig.ed().stage, Stage::Form { .. }));
    assert_eq!(rig.ed().spec.as_ref().unwrap().kind, "faketoken");
}

const KEY_PATH: [Key; 8] = [
    Key::Down,
    Key::Right,
    Key::Right,
    Key::Select,
    Key::Up,
    Key::Select,
    Key::Up,
    Key::Select,
];

fn walk_keys(s: &mut Setup) {
    press(s, &KEY_PATH);
}

#[cfg(feature = "os")]
#[test]
fn the_wifi_password_is_typed_by_moving_down_right_and_up_on_the_keys() {
    let net = FakeNetwork::wireless("hunter2");
    let mut rig = wifi_rig();
    let fx = boot_without_cable(&mut rig.setup);
    reply(
        &mut rig.setup,
        &fx,
        Reply::Scanned(Ok(net.networks.clone())),
    );
    press(&mut rig.setup, &[Key::Select]);
    walk_keys(&mut rig.setup);
    let kb = rig.setup.keyboard().unwrap();
    assert_eq!(kb.field.text(), "de3");
}

#[test]
fn a_source_field_is_typed_by_moving_down_right_and_up_on_the_keys() {
    let mut rig = Rig::new(vec![]);
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], vec![]);
    rig.keys(&[Key::Right, Key::Right, Key::Right, Key::Select]);
    rig.go_to_row(Row::Field("path"));
    rig.key(Key::Select);
    walk_keys(&mut rig.setup);
    assert_eq!(rig.setup.keyboard().unwrap().text(), "de3");
}

#[test]
fn a_card_with_no_sign_in_saves_from_its_form_and_loops_to_add_another() {
    let mut rig = Rig::new(vec![]);
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], vec![]);
    rig.keys(&[Key::Right, Key::Right, Key::Right, Key::Select]);
    assert_eq!(rig.ed().spec.as_ref().unwrap().kind, "fakeplain");
    rig.type_into("path", "/media");
    rig.go_to_row(Row::Save);
    rig.key(Key::Select);
    assert!(matches!(rig.setup.screen, Screen::AddAnother { .. }));
    assert_eq!(rig.saved()[0].path.as_deref(), Some("/media"));
}

#[test]
fn a_failed_test_returns_to_the_form_with_the_reason_and_the_typed_fields_kept() {
    let mut rig = Rig::new(vec![]);
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], vec![]);
    rig.keys(&[Key::Right, Key::Right, Key::Select]);
    rig.type_into("url", "nas.local");
    rig.type_into("credential", "wrong-key");
    rig.go_to_row(Row::Test);
    rig.key(Key::Select);
    assert!(matches!(rig.ed().stage, Stage::Form { .. }));
    assert_eq!(
        rig.ed().test,
        crate::sources::editor::TestState::Failed("The server did not accept that key".into())
    );
    assert_eq!(
        rig.ed().values.get("url").map(String::as_str),
        Some("http://nas.local:9000")
    );
    assert_eq!(
        rig.ed().values.get("credential").map(String::as_str),
        Some("wrong-key")
    );
    rig.type_into("credential", FAKE_TOKEN);
    rig.go_to_row(Row::Test);
    rig.key(Key::Select);
    assert!(matches!(
        rig.ed().test,
        crate::sources::editor::TestState::Passed(_)
    ));
    assert_eq!(rig.token.calls.lock().unwrap().len(), 2);
    rig.go_to_row(Row::Save);
    rig.key(Key::Select);
    assert_eq!(rig.saved().len(), 1);
}

#[test]
fn add_another_source_starts_a_fresh_grid_without_the_skip_card() {
    let mut rig = Rig::new(vec![]);
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], vec![]);
    assert!(rig.items().contains(&PickItem::Skip));
    rig.keys(&[Key::Right, Key::Right, Key::Right, Key::Select]);
    rig.type_into("path", "/a");
    rig.go_to_row(Row::Save);
    rig.key(Key::Select);
    assert!(matches!(
        rig.setup.screen,
        Screen::AddAnother { selected: 0 }
    ));
    rig.key(Key::Select);
    assert!(matches!(rig.setup.screen, Screen::Sources));
    assert!(rig.ed().is_picking());
    assert!(!rig.items().contains(&PickItem::Skip));
    rig.keys(&[Key::Right, Key::Right, Key::Right, Key::Select]);
    rig.type_into("path", "/b");
    rig.go_to_row(Row::Save);
    rig.key(Key::Select);
    assert_eq!(rig.saved().len(), 2);
}

#[test]
fn finishing_after_a_source_was_added_ends_setup_without_the_skip_marker() {
    let mut rig = Rig::new(vec![]);
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], vec![]);
    rig.keys(&[Key::Right, Key::Right, Key::Right, Key::Select]);
    rig.type_into("path", "/a");
    rig.go_to_row(Row::Save);
    rig.key(Key::Select);
    let fx = press(&mut rig.setup, &[Key::Down, Key::Select]);
    assert!(fx.is_empty());
    assert!(rig.setup.finished);
    assert!(matches!(rig.setup.screen, Screen::Done { added: 1 }));
}

#[test]
fn skip_ends_setup_with_no_sources_and_asks_for_the_marker() {
    let mut rig = Rig::new(vec![]);
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], vec![]);
    let last = rig.items().len() - 1;
    let fx = rig.setup.handle(Event::Highlight(last));
    rig.run(fx);
    let fx = rig.setup.handle(Event::Key(Key::Select));
    assert!(rig.setup.finished);
    assert!(matches!(rig.setup.screen, Screen::Done { added: 0 }));
    assert!(matches!(one(fx).action, Action::MarkDone));
    assert!(rig.saved().is_empty());
}

#[test]
fn a_slow_discovery_does_not_block_the_cards() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    assert!(is_detect(&fx[0]));
    assert!(rig.ed().is_detecting());
    rig.keys(&[Key::Right, Key::Select]);
    assert!(matches!(rig.ed().stage, Stage::Form { .. }));
}

#[test]
fn a_late_discovery_result_joins_the_row_and_the_focus_stays_on_the_same_card() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    rig.keys(&[Key::Right]);
    assert_eq!(rig.items()[rig.setup.selected()], PickItem::Type(0));
    reply_detect(&mut rig, &fx[0], found());
    assert_eq!(rig.items().len(), 6);
    assert_eq!(rig.items()[rig.setup.selected()], PickItem::Type(0));
    assert!(!rig.ed().is_detecting());
}

#[test]
fn a_late_discovery_result_does_not_move_the_focus_off_the_card_it_was_on() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], found());
    assert_eq!(rig.setup.selected(), 1);
    assert_eq!(rig.items()[1], PickItem::Address);
}

#[test]
fn a_server_already_saved_is_not_offered_again() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], found());
    rig.key(Key::Left);
    rig.key(Key::Select);
    rig.tick(2.0);
    rig.tick(2.0);
    rig.key(Key::Select);
    let fx = rig.setup.handle(Event::Tick(0.0));
    assert!(fx.is_empty());
    assert!(rig.ed().detected().is_empty());
}

#[test]
fn the_same_server_answering_twice_is_listed_once() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    reply_detect(
        &mut rig,
        &fx[0],
        vec![found()[0].clone(), found()[0].clone()],
    );
    assert_eq!(rig.ed().detected().len(), 1);
}

#[cfg(feature = "os")]
#[test]
fn back_from_the_grid_with_no_cable_returns_to_the_wifi_list() {
    let net = FakeNetwork::wireless("pw");
    let mut rig = wifi_rig();
    let fx = boot_without_cable(&mut rig.setup);
    reply(
        &mut rig.setup,
        &fx,
        Reply::Scanned(Ok(net.networks.clone())),
    );
    let fx = one(press(&mut rig.setup, &[Key::Down, Key::Down, Key::Select]));
    let fx = one(reply(&mut rig.setup, &fx, Reply::WifiConnected(Ok(()))));
    assert!(is_detect(&fx));
    assert!(matches!(rig.setup.screen, Screen::Sources));
    rig.back();
    assert!(matches!(rig.setup.screen, Screen::WifiList { .. }));
}

#[cfg(feature = "os")]
#[test]
fn a_cable_that_comes_up_during_the_grace_goes_to_the_grid_without_a_key() {
    let mut rig = wifi_rig();
    assert!(
        rig.setup
            .handle(Event::Boot {
                has_ethernet: false
            })
            .is_empty()
    );
    assert!(rig.setup.handle(Event::Tick(1.0)).is_empty());
    assert!(link(&mut rig.setup, false).is_empty());
    assert!(rig.setup.handle(Event::Tick(1.0)).is_empty());
    let fx = one(link(&mut rig.setup, true));
    assert!(is_detect(&fx));
    assert!(matches!(rig.setup.screen, Screen::Sources));
    assert!(rig.setup.has_ethernet);
}

#[cfg(feature = "os")]
#[test]
fn the_screen_stays_on_starting_until_the_grace_has_passed() {
    let mut rig = wifi_rig();
    rig.setup.handle(Event::Boot {
        has_ethernet: false,
    });
    assert!(
        rig.setup
            .handle(Event::Tick(LINK_GRACE_SECS - 0.5))
            .is_empty()
    );
    assert!(matches!(rig.setup.screen, Screen::Starting));
    let fx = one(rig.setup.handle(Event::Tick(0.5)));
    assert!(matches!(fx.action, Action::ScanWifi));
}

#[cfg(feature = "os")]
#[test]
fn a_cable_that_comes_up_while_wifi_is_showing_goes_to_the_grid() {
    let net = FakeNetwork::wireless("pw");
    let mut rig = wifi_rig();
    let scan = boot_without_cable(&mut rig.setup);
    let fx = one(link(&mut rig.setup, true));
    assert!(is_detect(&fx));
    assert!(
        reply(
            &mut rig.setup,
            &scan,
            Reply::Scanned(Ok(net.networks.clone()))
        )
        .is_empty()
    );
    assert!(matches!(rig.setup.screen, Screen::Sources));

    let mut rig = wifi_rig();
    let fx = boot_without_cable(&mut rig.setup);
    reply(
        &mut rig.setup,
        &fx,
        Reply::Scanned(Ok(net.networks.clone())),
    );
    assert!(matches!(rig.setup.screen, Screen::WifiList { .. }));
    let fx = one(link(&mut rig.setup, true));
    assert!(is_detect(&fx));
    assert!(matches!(rig.setup.screen, Screen::Sources));
}

#[test]
fn link_flapping_after_a_source_was_chosen_changes_nothing() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], found());
    rig.key(Key::Left);
    rig.key(Key::Select);
    assert!(link(&mut rig.setup, false).is_empty());
    assert!(link(&mut rig.setup, true).is_empty());
    assert!(link(&mut rig.setup, false).is_empty());
    assert!(matches!(rig.ed().stage, Stage::QuickConnect { .. }));
}

#[test]
fn link_flapping_on_the_grid_does_not_restart_detection() {
    let mut rig = Rig::new(found());
    rig.boot();
    assert!(link(&mut rig.setup, false).is_empty());
    assert!(link(&mut rig.setup, true).is_empty());
    assert!(matches!(rig.setup.screen, Screen::Sources));
}

#[cfg(feature = "os")]
#[test]
fn a_late_cable_does_not_interrupt_a_wifi_attempt() {
    let net = FakeNetwork::wireless("pw");
    let mut rig = wifi_rig();
    let fx = boot_without_cable(&mut rig.setup);
    reply(
        &mut rig.setup,
        &fx,
        Reply::Scanned(Ok(net.networks.clone())),
    );
    let fx = one(press(&mut rig.setup, &[Key::Down, Key::Down, Key::Select]));
    assert!(link(&mut rig.setup, true).is_empty());
    assert!(matches!(rig.setup.screen, Screen::WifiConnecting { .. }));
    let fx = one(reply(&mut rig.setup, &fx, Reply::WifiConnected(Ok(()))));
    assert!(is_detect(&fx));
}

#[cfg(feature = "os")]
#[test]
fn a_box_with_no_cable_ever_still_gets_the_wifi_list() {
    let net = FakeNetwork::wireless("pw");
    let mut rig = wifi_rig();
    let fx = boot_without_cable(&mut rig.setup);
    assert!(matches!(fx.action, Action::ScanWifi));
    for _ in 0..5 {
        assert!(link(&mut rig.setup, false).is_empty());
    }
    reply(
        &mut rig.setup,
        &fx,
        Reply::Scanned(Ok(net.networks.clone())),
    );
    let Screen::WifiList { networks, .. } = &rig.setup.screen else {
        panic!("{:?}", rig.setup.screen)
    };
    let names: Vec<_> = networks.iter().map(|n| n.ssid.as_str()).collect();
    assert_eq!(
        names,
        ["Hollow Oak 5G", "Hollow Oak", "Cafe Guest", "PrintBox 2C71"]
    );
}

#[cfg(feature = "os")]
#[test]
fn a_secured_network_asks_for_a_password_and_a_wrong_one_can_be_retried() {
    let net = FakeNetwork::wireless("hunter2");
    let mut rig = wifi_rig();
    let fx = boot_without_cable(&mut rig.setup);
    reply(
        &mut rig.setup,
        &fx,
        Reply::Scanned(Ok(net.networks.clone())),
    );
    assert!(press(&mut rig.setup, &[Key::Select]).is_empty());
    assert!(matches!(rig.setup.screen, Screen::WifiPassword { .. }));
    type_text(&mut rig.setup, "nope");
    let fx = one(done_key(&mut rig.setup));
    assert!(matches!(
        &fx.action,
        Action::ConnectWifi { ssid, password } if ssid == "Hollow Oak 5G" && password.as_deref() == Some("nope")
    ));
    reply(
        &mut rig.setup,
        &fx,
        Reply::WifiConnected(Err("bad password".into())),
    );
    assert!(matches!(rig.setup.screen, Screen::WifiFailed { .. }));
    assert!(press(&mut rig.setup, &[Key::Select]).is_empty());
    assert!(matches!(rig.setup.screen, Screen::WifiPassword { .. }));
    type_text(&mut rig.setup, "hunter2");
    let fx = one(done_key(&mut rig.setup));
    let fx = one(reply(&mut rig.setup, &fx, Reply::WifiConnected(Ok(()))));
    assert!(is_detect(&fx));
}

#[cfg(feature = "os")]
#[test]
fn an_open_network_connects_without_a_password() {
    let net = FakeNetwork::wireless("x");
    let mut rig = wifi_rig();
    let fx = boot_without_cable(&mut rig.setup);
    reply(
        &mut rig.setup,
        &fx,
        Reply::Scanned(Ok(net.networks.clone())),
    );
    let fx = one(press(&mut rig.setup, &[Key::Down, Key::Down, Key::Select]));
    assert!(matches!(
        &fx.action,
        Action::ConnectWifi { ssid, password } if ssid == "Cafe Guest" && password.is_none()
    ));
}

#[cfg(feature = "os")]
#[test]
fn an_empty_wifi_password_is_not_submitted() {
    let net = FakeNetwork::wireless("x");
    let mut rig = wifi_rig();
    let fx = boot_without_cable(&mut rig.setup);
    reply(
        &mut rig.setup,
        &fx,
        Reply::Scanned(Ok(net.networks.clone())),
    );
    press(&mut rig.setup, &[Key::Select]);
    assert!(done_key(&mut rig.setup).is_empty());
    assert!(matches!(rig.setup.screen, Screen::WifiPassword { .. }));
}

#[test]
fn late_replies_and_polls_from_an_earlier_grid_are_ignored() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], found());
    rig.key(Key::Left);
    rig.key(Key::Select);
    rig.tick(2.0);
    rig.tick(2.0);
    rig.key(Key::Select);
    let old = fx[0].clone();
    let Action::Source(generation, _) = &old.action else {
        panic!()
    };
    let more = rig.setup.handle(Event::Reply {
        id: old.id,
        reply: Reply::Source(
            *generation,
            crate::sources::editor::Reply::Detected(Ok(vec![fake_found("Ghost", "http://ghost")])),
        ),
    });
    assert!(more.is_empty());
    assert!(rig.ed().detected().iter().all(|d| d.found.label != "Ghost"));
}

#[test]
fn quick_connect_states_are_polled_on_a_timer() {
    let mut rig = Rig::new(found());
    let fx = rig.boot();
    reply_detect(&mut rig, &fx[0], found());
    rig.key(Key::Left);
    rig.key(Key::Select);
    assert!(rig.setup.handle(Event::Tick(1.0)).is_empty());
    let fx = one(rig.setup.handle(Event::Tick(1.0)));
    let Action::Source(_, eff) = &fx.action else {
        panic!()
    };
    assert!(matches!(eff.task, Task::QuickConnectPoll { .. }));
    let _ = QuickConnectState::Pending;
}

#[test]
fn the_runner_drives_the_machine_against_fakes_to_a_saved_source() {
    let net = Arc::new(FakeNetwork::wired());
    let jelly = Arc::new(FakeBackend::new().with_found(found()));
    let conns = fake_connectors(
        jelly.clone(),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let marks = Arc::new(std::sync::Mutex::new(0));
    let sink = marks.clone();
    let runner = Runner::new(
        net,
        conns.clone(),
        Arc::new(move || {
            *sink.lock().unwrap() += 1;
            Ok(())
        }),
    );
    let (c, b) = (conns, book.clone());
    let mut s = Setup::new(Arc::new(move || {
        crate::sources::Editor::add(fake_specs(), c.clone(), b.clone())
    }));
    let fx = s.handle(Event::Boot {
        has_ethernet: runner.has_ethernet(),
    });
    runner.run(fx);
    let start = std::time::Instant::now();
    let mut picked = false;
    while !matches!(s.screen, Screen::AddAnother { .. }) && start.elapsed().as_secs() < 10 {
        for ev in runner.poll() {
            let fx = s.handle(ev);
            runner.run(fx);
        }
        if !picked && s.editor().is_some_and(|e| !e.detected().is_empty()) {
            picked = true;
            let fx = s.handle(Event::Key(Key::Left));
            runner.run(fx);
            let fx = s.handle(Event::Key(Key::Select));
            runner.run(fx);
        }
        let fx = s.handle(Event::Tick(1.0));
        runner.run(fx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(matches!(s.screen, Screen::AddAnother { .. }));
    assert_eq!(book.config().unwrap().providers.len(), 1);
    let calls = jelly.calls.lock().unwrap();
    assert_eq!(calls[0], "discover");
    assert!(calls.contains(&"qc_finish".to_string()));
}
