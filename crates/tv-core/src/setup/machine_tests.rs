use super::fakes::{FakeNetwork, FakeServer};
use super::machine::{Action, Effect, Event, LINK_GRACE_SECS, Reply, Screen, Setup};
use super::{ApiError, QuickConnectState, Runner, Server, Session, Ticket};
use crate::focus::Key;
use std::sync::Arc;

fn session() -> Session {
    Session {
        user_id: "u".into(),
        user_name: "ada".into(),
        token: "t".into(),
    }
}

fn server() -> Server {
    FakeServer::sample()
}

fn reply(s: &mut Setup, fx: &Effect, r: Reply) -> Vec<Effect> {
    s.handle(Event::Reply {
        id: fx.id,
        reply: r,
    })
}

fn one(fx: Vec<Effect>) -> Effect {
    assert_eq!(fx.len(), 1, "{fx:?}");
    fx.into_iter().next().unwrap()
}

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

#[test]
fn a_cable_that_comes_up_during_the_grace_goes_to_discovery_without_a_key() {
    let mut s = Setup::new();
    assert!(
        s.handle(Event::Boot {
            has_ethernet: false
        })
        .is_empty()
    );
    assert!(s.handle(Event::Tick(1.0)).is_empty());
    assert!(link(&mut s, false).is_empty());
    assert!(s.handle(Event::Tick(1.0)).is_empty());
    let fx = one(link(&mut s, true));
    assert_eq!(fx.action, Action::Discover);
    assert!(matches!(s.screen, Screen::Discovering));
    assert!(s.has_ethernet);
}

#[test]
fn the_screen_stays_on_starting_until_the_grace_has_passed() {
    let mut s = Setup::new();
    s.handle(Event::Boot {
        has_ethernet: false,
    });
    assert!(s.handle(Event::Tick(LINK_GRACE_SECS - 0.5)).is_empty());
    assert!(matches!(s.screen, Screen::Starting));
    let fx = one(s.handle(Event::Tick(0.5)));
    assert_eq!(fx.action, Action::ScanWifi);
}

#[test]
fn a_cable_that_comes_up_while_wifi_is_showing_goes_to_discovery() {
    let net = FakeNetwork::wireless("pw");
    let mut s = Setup::new();
    let scan = boot_without_cable(&mut s);
    let fx = one(link(&mut s, true));
    assert_eq!(fx.action, Action::Discover);
    assert!(reply(&mut s, &scan, Reply::Scanned(Ok(net.networks.clone()))).is_empty());
    assert!(matches!(s.screen, Screen::Discovering));

    let mut s = Setup::new();
    let fx = boot_without_cable(&mut s);
    reply(&mut s, &fx, Reply::Scanned(Ok(net.networks.clone())));
    assert!(matches!(s.screen, Screen::WifiList { .. }));
    let fx = one(link(&mut s, true));
    assert_eq!(fx.action, Action::Discover);
    assert!(matches!(s.screen, Screen::Discovering));
}

#[test]
fn link_flapping_after_a_server_was_chosen_changes_nothing() {
    let mut s = Setup::new();
    to_quick_connect(&mut s);
    assert!(link(&mut s, false).is_empty());
    assert!(link(&mut s, true).is_empty());
    assert!(link(&mut s, false).is_empty());
    assert!(matches!(s.screen, Screen::QuickConnect { .. }));
}

#[test]
fn link_flapping_while_discovering_does_not_restart_it() {
    let mut s = Setup::new();
    s.handle(Event::Boot { has_ethernet: true });
    assert!(link(&mut s, false).is_empty());
    assert!(link(&mut s, true).is_empty());
    assert!(matches!(s.screen, Screen::Discovering));
}

#[test]
fn a_late_cable_does_not_interrupt_a_wifi_attempt() {
    let net = FakeNetwork::wireless("pw");
    let mut s = Setup::new();
    let fx = boot_without_cable(&mut s);
    reply(&mut s, &fx, Reply::Scanned(Ok(net.networks.clone())));
    let fx = one(press(&mut s, &[Key::Down, Key::Down, Key::Select]));
    assert!(link(&mut s, true).is_empty());
    assert!(matches!(s.screen, Screen::WifiConnecting { .. }));
    let fx = one(reply(&mut s, &fx, Reply::WifiConnected(Ok(()))));
    assert_eq!(fx.action, Action::Discover);
}

#[test]
fn a_box_with_no_cable_ever_still_gets_the_wifi_list() {
    let net = FakeNetwork::wireless("pw");
    let mut s = Setup::new();
    let fx = boot_without_cable(&mut s);
    assert_eq!(fx.action, Action::ScanWifi);
    for _ in 0..5 {
        assert!(link(&mut s, false).is_empty());
    }
    reply(&mut s, &fx, Reply::Scanned(Ok(net.networks.clone())));
    assert!(matches!(s.screen, Screen::WifiList { .. }));
}

fn press(s: &mut Setup, keys: &[Key]) -> Vec<Effect> {
    let mut out = Vec::new();
    for k in keys {
        out.extend(s.handle(Event::Key(*k)));
    }
    out
}

fn type_text(s: &mut Setup, text: &str) {
    for c in text.chars() {
        s.handle(Event::Text(c));
    }
}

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

fn to_quick_connect(s: &mut Setup) {
    let fx = one(s.handle(Event::Boot { has_ethernet: true }));
    let fx = one(reply(s, &fx, Reply::Discovered(Ok(vec![server()]))));
    assert!(matches!(fx.action, Action::StartQuickConnect { .. }));
    reply(
        s,
        &fx,
        Reply::QuickConnectStarted(Ok(Ticket {
            code: "123456".into(),
            secret: "sec".into(),
        })),
    );
}

#[test]
fn ethernet_goes_straight_to_discovery() {
    let mut s = Setup::new();
    let fx = one(s.handle(Event::Boot { has_ethernet: true }));
    assert_eq!(fx.action, Action::Discover);
    assert!(matches!(s.screen, Screen::Discovering));
}

#[test]
fn no_ethernet_scans_wifi_and_lists_the_strongest_first_without_duplicates() {
    let net = FakeNetwork::wireless("hunter2");
    let mut s = Setup::new();
    let fx = boot_without_cable(&mut s);
    assert_eq!(fx.action, Action::ScanWifi);
    reply(&mut s, &fx, Reply::Scanned(Ok(net.networks.clone())));
    let Screen::WifiList { networks, .. } = &s.screen else {
        panic!("{:?}", s.screen)
    };
    let names: Vec<_> = networks.iter().map(|n| n.ssid.as_str()).collect();
    assert_eq!(
        names,
        ["Hollow Oak 5G", "Hollow Oak", "Cafe Guest", "PrintBox 2C71"]
    );
}

#[test]
fn a_secured_network_asks_for_a_password_and_a_wrong_one_can_be_retried() {
    let net = FakeNetwork::wireless("hunter2");
    let mut s = Setup::new();
    let fx = boot_without_cable(&mut s);
    reply(&mut s, &fx, Reply::Scanned(Ok(net.networks.clone())));
    assert!(press(&mut s, &[Key::Select]).is_empty());
    assert!(matches!(s.screen, Screen::WifiPassword { .. }));
    type_text(&mut s, "nope");
    let fx = one(done_key(&mut s));
    assert_eq!(
        fx.action,
        Action::ConnectWifi {
            ssid: "Hollow Oak 5G".into(),
            password: Some("nope".into())
        }
    );
    reply(
        &mut s,
        &fx,
        Reply::WifiConnected(Err("bad password".into())),
    );
    assert!(matches!(s.screen, Screen::WifiFailed { .. }));
    assert!(press(&mut s, &[Key::Select]).is_empty());
    let Screen::WifiPassword { keyboard, .. } = &s.screen else {
        panic!("{:?}", s.screen)
    };
    assert!(keyboard.text().is_empty());
    type_text(&mut s, "hunter2");
    let fx = one(done_key(&mut s));
    let fx = one(reply(&mut s, &fx, Reply::WifiConnected(Ok(()))));
    assert_eq!(fx.action, Action::Discover);
}

#[test]
fn an_open_network_connects_without_a_password() {
    let net = FakeNetwork::wireless("x");
    let mut s = Setup::new();
    let fx = boot_without_cable(&mut s);
    reply(&mut s, &fx, Reply::Scanned(Ok(net.networks.clone())));
    let fx = one(press(&mut s, &[Key::Down, Key::Down, Key::Select]));
    assert_eq!(
        fx.action,
        Action::ConnectWifi {
            ssid: "Cafe Guest".into(),
            password: None
        }
    );
}

#[test]
fn an_empty_wifi_password_is_not_submitted() {
    let net = FakeNetwork::wireless("x");
    let mut s = Setup::new();
    let fx = boot_without_cable(&mut s);
    reply(&mut s, &fx, Reply::Scanned(Ok(net.networks.clone())));
    press(&mut s, &[Key::Select]);
    assert!(done_key(&mut s).is_empty());
    assert!(matches!(s.screen, Screen::WifiPassword { .. }));
}

#[test]
fn one_server_skips_the_list_and_starts_quick_connect() {
    let mut s = Setup::new();
    to_quick_connect(&mut s);
    let Screen::QuickConnect { code, .. } = &s.screen else {
        panic!("{:?}", s.screen)
    };
    assert_eq!(code.as_deref(), Some("123456"));
}

#[test]
fn several_servers_show_a_list_and_the_choice_is_used() {
    let mut s = Setup::new();
    let fx = one(s.handle(Event::Boot { has_ethernet: true }));
    let other = Server {
        id: "b".into(),
        name: "Garage".into(),
        address: "http://192.168.1.30:8096".into(),
    };
    assert!(reply(&mut s, &fx, Reply::Discovered(Ok(vec![server(), other]))).is_empty());
    assert!(matches!(s.screen, Screen::ServerList { .. }));
    let fx = one(press(&mut s, &[Key::Down, Key::Select]));
    assert_eq!(
        fx.action,
        Action::StartQuickConnect {
            address: "http://192.168.1.30:8096".into()
        }
    );
}

#[test]
fn no_servers_offers_a_manual_address_and_it_is_probed() {
    let mut s = Setup::new();
    let fx = one(s.handle(Event::Boot { has_ethernet: true }));
    reply(&mut s, &fx, Reply::Discovered(Ok(vec![])));
    assert!(matches!(s.screen, Screen::NoServers { .. }));
    press(&mut s, &[Key::Down, Key::Select]);
    assert!(matches!(s.screen, Screen::Address { .. }));
    type_text(&mut s, "192.168.1.20");
    let fx = one(done_key(&mut s));
    assert_eq!(
        fx.action,
        Action::Probe {
            address: "http://192.168.1.20:8096".into()
        }
    );
    let fx = one(reply(&mut s, &fx, Reply::Probed(Ok(server()))));
    assert!(matches!(fx.action, Action::StartQuickConnect { .. }));
}

#[test]
fn a_bad_address_stays_on_the_keyboard_with_a_notice() {
    let mut s = Setup::new();
    let fx = one(s.handle(Event::Boot { has_ethernet: true }));
    reply(&mut s, &fx, Reply::Discovered(Ok(vec![])));
    press(&mut s, &[Key::Down, Key::Select]);
    type_text(&mut s, "ftp://x");
    assert!(done_key(&mut s).is_empty());
    let Screen::Address { notice, .. } = &s.screen else {
        panic!("{:?}", s.screen)
    };
    assert!(notice.is_some());
}

#[test]
fn an_unreachable_manual_address_offers_retry() {
    let mut s = Setup::new();
    let fx = one(s.handle(Event::Boot { has_ethernet: true }));
    reply(&mut s, &fx, Reply::Discovered(Ok(vec![])));
    press(&mut s, &[Key::Down, Key::Select]);
    type_text(&mut s, "10.9.9.9");
    let fx = one(done_key(&mut s));
    reply(
        &mut s,
        &fx,
        Reply::Probed(Err(ApiError::Unreachable("timed out".into()))),
    );
    assert!(matches!(s.screen, Screen::ServerUnreachable { .. }));
    let fx = one(press(&mut s, &[Key::Select]));
    assert!(matches!(fx.action, Action::Probe { .. }));
}

#[test]
fn quick_connect_polls_on_a_timer_and_signs_in_when_approved() {
    let mut s = Setup::new();
    to_quick_connect(&mut s);
    assert!(s.handle(Event::Tick(0.5)).is_empty());
    let fx = one(s.handle(Event::Tick(2.0)));
    assert_eq!(
        fx.action,
        Action::PollQuickConnect {
            address: server().address,
            secret: "sec".into()
        }
    );
    assert!(s.handle(Event::Tick(5.0)).is_empty());
    assert!(
        reply(
            &mut s,
            &fx,
            Reply::QuickConnectPolled(Ok(QuickConnectState::Pending))
        )
        .is_empty()
    );
    let fx = one(s.handle(Event::Tick(2.1)));
    let fx = one(reply(
        &mut s,
        &fx,
        Reply::QuickConnectPolled(Ok(QuickConnectState::Authorized)),
    ));
    assert!(matches!(fx.action, Action::OpenQuickConnectSession { .. }));
    let fx = one(reply(&mut s, &fx, Reply::SessionOpened(Ok(session()))));
    assert!(matches!(fx.action, Action::Save { .. }));
    assert!(!s.finished);
    reply(&mut s, &fx, Reply::Saved(Ok(())));
    assert!(s.finished);
    assert!(matches!(s.screen, Screen::Done { .. }));
}

#[test]
fn an_expired_code_is_replaced_by_a_new_one() {
    let mut s = Setup::new();
    to_quick_connect(&mut s);
    let fx = one(s.handle(Event::Tick(2.1)));
    let fx = one(reply(
        &mut s,
        &fx,
        Reply::QuickConnectPolled(Ok(QuickConnectState::Expired)),
    ));
    assert!(matches!(fx.action, Action::StartQuickConnect { .. }));
    let Screen::QuickConnect { code, .. } = &s.screen else {
        panic!()
    };
    assert!(code.is_none());
    reply(
        &mut s,
        &fx,
        Reply::QuickConnectStarted(Ok(Ticket {
            code: "999000".into(),
            secret: "new".into(),
        })),
    );
    let Screen::QuickConnect { code, .. } = &s.screen else {
        panic!()
    };
    assert_eq!(code.as_deref(), Some("999000"));
}

#[test]
fn three_failed_polls_in_a_row_show_an_error_but_one_does_not() {
    let mut s = Setup::new();
    to_quick_connect(&mut s);
    for i in 0..3 {
        let fx = one(s.handle(Event::Tick(2.1)));
        reply(
            &mut s,
            &fx,
            Reply::QuickConnectPolled(Err(ApiError::Unreachable("gone".into()))),
        );
        let failed = matches!(s.screen, Screen::SignInFailed { .. });
        assert_eq!(failed, i == 2);
    }
}

#[test]
fn quick_connect_switched_off_falls_back_to_the_user_name() {
    let mut s = Setup::new();
    let fx = one(s.handle(Event::Boot { has_ethernet: true }));
    let fx = one(reply(&mut s, &fx, Reply::Discovered(Ok(vec![server()]))));
    reply(
        &mut s,
        &fx,
        Reply::QuickConnectStarted(Err(ApiError::Rejected("401".into()))),
    );
    assert!(matches!(
        s.screen,
        Screen::UserName {
            notice: Some(_),
            ..
        }
    ));
}

#[test]
fn user_and_password_sign_in_and_a_wrong_password_can_be_retried() {
    let mut s = Setup::new();
    to_quick_connect(&mut s);
    press(&mut s, &[Key::Select]);
    assert!(matches!(s.screen, Screen::UserName { .. }));
    type_text(&mut s, "ada");
    assert!(done_key(&mut s).is_empty());
    assert!(matches!(s.screen, Screen::Password { .. }));
    type_text(&mut s, "wrong");
    let fx = one(done_key(&mut s));
    assert_eq!(
        fx.action,
        Action::Login {
            address: server().address,
            user: "ada".into(),
            password: "wrong".into()
        }
    );
    reply(
        &mut s,
        &fx,
        Reply::SessionOpened(Err(ApiError::Rejected("401".into()))),
    );
    let Screen::SignInFailed { reason, .. } = &s.screen else {
        panic!()
    };
    assert!(reason.contains("not accepted"));
    press(&mut s, &[Key::Select]);
    assert!(matches!(s.screen, Screen::UserName { .. }));
}

#[test]
fn a_save_failure_is_shown_and_not_treated_as_finished() {
    let mut s = Setup::new();
    to_quick_connect(&mut s);
    let fx = one(s.handle(Event::Tick(2.1)));
    let fx = one(reply(
        &mut s,
        &fx,
        Reply::QuickConnectPolled(Ok(QuickConnectState::Authorized)),
    ));
    let fx = one(reply(&mut s, &fx, Reply::SessionOpened(Ok(session()))));
    reply(&mut s, &fx, Reply::Saved(Err("disk full".into())));
    assert!(!s.finished);
    assert!(matches!(s.screen, Screen::SignInFailed { .. }));
}

#[test]
fn late_replies_are_ignored() {
    let mut s = Setup::new();
    let fx = one(s.handle(Event::Boot { has_ethernet: true }));
    let stale = fx.clone();
    reply(&mut s, &fx, Reply::Discovered(Ok(vec![])));
    assert!(matches!(s.screen, Screen::NoServers { .. }));
    assert!(reply(&mut s, &stale, Reply::Discovered(Ok(vec![server()]))).is_empty());
    assert!(matches!(s.screen, Screen::NoServers { .. }));
}

#[test]
fn a_reply_after_backing_out_of_a_wait_is_ignored() {
    let net = FakeNetwork::wireless("pw");
    let mut s = Setup::new();
    let fx = boot_without_cable(&mut s);
    reply(&mut s, &fx, Reply::Scanned(Ok(net.networks.clone())));
    let fx = one(press(&mut s, &[Key::Down, Key::Down, Key::Select]));
    assert!(matches!(s.screen, Screen::WifiConnecting { .. }));
    press(&mut s, &[Key::Back]);
    assert!(matches!(s.screen, Screen::WifiList { .. }));
    assert!(reply(&mut s, &fx, Reply::WifiConnected(Ok(()))).is_empty());
    assert!(matches!(s.screen, Screen::WifiList { .. }));
}

#[test]
fn a_poll_reply_after_leaving_quick_connect_is_ignored() {
    let mut s = Setup::new();
    to_quick_connect(&mut s);
    let fx = one(s.handle(Event::Tick(2.1)));
    press(&mut s, &[Key::Back]);
    assert!(matches!(
        s.screen,
        Screen::NoServers { .. } | Screen::ServerList { .. }
    ));
    assert!(
        reply(
            &mut s,
            &fx,
            Reply::QuickConnectPolled(Ok(QuickConnectState::Authorized))
        )
        .is_empty()
    );
    assert!(!matches!(s.screen, Screen::SigningIn { .. }));
}

#[test]
fn boot_twice_and_keys_during_a_wait_do_nothing_harmful() {
    let mut s = Setup::new();
    s.handle(Event::Boot { has_ethernet: true });
    assert!(
        s.handle(Event::Boot {
            has_ethernet: false
        })
        .is_empty()
    );
    assert!(press(&mut s, &[Key::Select, Key::Up, Key::Left]).is_empty());
    assert!(matches!(s.screen, Screen::Discovering));
}

#[test]
fn selection_stays_inside_the_menu() {
    let mut s = Setup::new();
    let fx = one(s.handle(Event::Boot { has_ethernet: true }));
    reply(&mut s, &fx, Reply::Discovered(Ok(vec![])));
    press(&mut s, &[Key::Up, Key::Up]);
    assert_eq!(s.selected(), 0);
    press(&mut s, &[Key::Down, Key::Down, Key::Down, Key::Down]);
    assert_eq!(s.selected(), 1);
}

#[test]
fn the_runner_drives_the_machine_against_fakes_to_a_saved_login() {
    let net = Arc::new(FakeNetwork::wired());
    let api = Arc::new(FakeServer::new(vec![server()]));
    let saved = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = saved.clone();
    let runner = Runner::new(
        net,
        api.clone(),
        Arc::new(move |srv: &Server, sess: &Session| {
            sink.lock().unwrap().push((srv.clone(), sess.clone()));
            Ok(())
        }),
    );
    let mut s = Setup::new();
    let fx = s.handle(Event::Boot {
        has_ethernet: runner.has_ethernet(),
    });
    runner.run(fx);
    let start = std::time::Instant::now();
    while !s.finished && start.elapsed().as_secs() < 10 {
        for ev in runner.poll() {
            let fx = s.handle(ev);
            runner.run(fx);
        }
        let fx = s.handle(Event::Tick(1.0));
        runner.run(fx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(s.finished);
    let saved = saved.lock().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].1.token, "token-1");
    let calls = api.calls.lock().unwrap();
    assert_eq!(calls[0], "discover");
    assert!(calls.contains(&"qc_session".to_string()));
}
