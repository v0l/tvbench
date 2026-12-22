use std::sync::Arc;
use std::time::Duration;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::scenes::{SIZES, rect_violations, violations};
use tv_app::stage::Stage;
use tv_core::netctl::Request;
use tv_core::netengine::Ipv4Settings;
use tv_core::netfake::FakeBackend;
use tv_core::network::{NetworkState, SharedProbe};

type Boxes = Vec<(String, f32, f32, f32, f32)>;
type Framed = (Boxes, Vec<glass_bench_core::geom::Rect>);

fn rig(backend: FakeBackend) -> (App, Arc<FakeBackend>) {
    let b = Arc::new(backend);
    let mut a = App::new();
    a.env.net_backend = b.clone();
    a.wait_loaded();
    a.open_network();
    pump(&mut a);
    (a, b)
}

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

fn choose(a: &mut App, title: &str) {
    assert!(
        a.network_mut().unwrap().select_row(title),
        "no row {title}: {:?}",
        a.network().unwrap().labels()
    );
    a.press(Key::Select);
    pump(a);
}

fn value_of(a: &App, title: &str) -> String {
    a.network()
        .unwrap()
        .values()
        .into_iter()
        .find(|(t, _)| t == title)
        .map(|v| v.1)
        .unwrap_or_else(|| panic!("no row {title}"))
}

fn message(a: &App) -> String {
    a.network().unwrap().message().unwrap_or("").to_string()
}

#[test]
fn the_status_page_shows_interfaces_the_name_and_a_checked_internet_line() {
    let (a, _) = rig(FakeBackend::pi());
    let n = a.network().unwrap();
    let labels = n.labels();
    assert!(labels.iter().any(|l| l == "Ethernet end0"));
    assert!(labels.iter().any(|l| l == "Wi-Fi wlan0"));
    assert_eq!(value_of(&a, "Ethernet end0"), "Connected, 1000 Mb/s");
    assert_eq!(value_of(&a, "Wi-Fi wlan0"), "Not connected");
    assert_eq!(value_of(&a, "Internet reachable"), "Yes");
    assert_eq!(value_of(&a, "Device name"), "tvbench");
}

#[test]
fn internet_reachable_is_no_when_the_router_does_not_answer() {
    let f = FakeBackend::pi();
    f.set_tcp_answers(false);
    let (a, _) = rig(f);
    assert_eq!(value_of(&a, "Internet reachable"), "No");
}

#[test]
fn a_wrong_wifi_password_shows_a_clear_error_and_a_retry_connects() {
    let (mut a, b) = rig(FakeBackend::wifi_only());
    choose(&mut a, "Wi-Fi");
    assert_eq!(a.network().unwrap().page_name(), "wifi");
    let labels = a.network().unwrap().labels();
    assert_eq!(labels[0], "Hollow Oak 5G");
    assert_eq!(value_of(&a, "Hollow Oak"), "Saved");
    choose(&mut a, "Hollow Oak 5G");
    assert!(a.network().unwrap().in_text_entry());
    assert!(a.text_entry_active());
    a.type_text("nope");
    a.network_mut().unwrap().submit();
    pump(&mut a);
    assert_eq!(message(&a), "The password was not accepted");
    assert!(!a.network().unwrap().in_text_entry());
    choose(&mut a, "Hollow Oak 5G");
    a.type_text("hunter2");
    a.network_mut().unwrap().submit();
    pump(&mut a);
    assert_eq!(message(&a), "Connected to Hollow Oak 5G");
    assert_eq!(value_of(&a, "Hollow Oak 5G"), "Connected");
    assert!(
        b.sent()
            .iter()
            .any(|r| matches!(r, Request::WifiConnect { ssid, .. } if ssid == "Hollow Oak 5G"))
    );
}

#[test]
fn an_open_network_joins_without_a_password() {
    let (mut a, _) = rig(FakeBackend::wifi_only());
    choose(&mut a, "Wi-Fi");
    choose(&mut a, "Cafe Guest");
    assert!(!a.network().unwrap().in_text_entry());
    assert_eq!(message(&a), "Connected to Cafe Guest");
}

#[test]
fn a_saved_network_is_forgotten_and_a_connected_one_disconnects() {
    let (mut a, b) = rig(FakeBackend::pi());
    choose(&mut a, "Wi-Fi");
    choose(&mut a, "Hollow Oak");
    assert_eq!(a.network().unwrap().page_name(), "network");
    choose(&mut a, "Connect");
    assert_eq!(message(&a), "Connected to Hollow Oak");
    choose(&mut a, "Hollow Oak");
    choose(&mut a, "Disconnect");
    assert_eq!(message(&a), "Disconnected");
    choose(&mut a, "Hollow Oak");
    choose(&mut a, "Forget");
    assert_eq!(message(&a), "Forgotten");
    assert_eq!(a.network().unwrap().page_name(), "wifi");
    assert_ne!(value_of(&a, "Hollow Oak"), "Saved");
    assert!(b.sent().contains(&Request::WifiForget("Hollow Oak".into())));
}

#[test]
fn a_hidden_network_is_typed_by_name_then_by_password() {
    let (mut a, b) = rig(FakeBackend::wifi_only());
    choose(&mut a, "Wi-Fi");
    choose(&mut a, "Hidden network");
    a.type_text("Quiet Net");
    a.network_mut().unwrap().submit();
    assert!(a.network().unwrap().in_text_entry());
    a.type_text("hunter2");
    a.network_mut().unwrap().submit();
    pump(&mut a);
    assert!(
        b.sent().iter().any(
            |r| matches!(r, Request::WifiConnect { ssid, hidden: true } if ssid == "Quiet Net")
        )
    );
}

#[test]
fn the_password_is_masked_until_shown() {
    let (mut a, _) = rig(FakeBackend::wifi_only());
    choose(&mut a, "Wi-Fi");
    choose(&mut a, "Hollow Oak 5G");
    a.type_text("abc");
    let kb = a.network().unwrap().keyboard().unwrap();
    assert!(kb.field.masked());
    assert_eq!(kb.shown(), "\u{2022}\u{2022}\u{2022}");
}

#[test]
fn a_service_that_never_answers_ends_the_wait() {
    let dir = std::env::temp_dir().join(format!("tvb-netui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let b = Arc::new(tv_core::netsys::SystemBackend::at(
        "/nonexistent-nmcli",
        "/nonexistent",
        "/nonexistent",
        &dir,
    ));
    let mut a = App::new();
    a.env.net_backend = b;
    a.open_network();
    for _ in 0..60 {
        a.step(0.1);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(message(&a), "NetworkManager is not available");
    a.network_mut().unwrap().select_row("Wi-Fi");
    a.press(Key::Select);
    a.network_mut().unwrap().select_row("Hidden network");
    a.press(Key::Select);
    a.type_text("x");
    a.network_mut().unwrap().submit();
    a.type_text("pw");
    a.network_mut().unwrap().submit();
    assert!(a.network().unwrap().busy());
    for _ in 0..500 {
        a.step(0.1);
    }
    assert!(!a.network().unwrap().busy());
    assert!(message(&a).contains("did not finish"));
    let _ = std::fs::remove_dir_all(dir);
}

fn to_static(a: &mut App, addr: &str, prefix: &str, gw: &str) {
    choose(a, "Addressing");
    choose(a, "Mode");
    let n = a.network_mut().unwrap();
    n.set_field(0, addr);
    n.set_field(1, prefix);
    n.set_field(2, gw);
    n.set_field(3, "192.168.1.1");
    n.set_field(4, "");
}

#[test]
fn a_static_address_asks_to_keep_and_an_unanswered_prompt_reverts() {
    let (mut a, b) = rig(FakeBackend::pi());
    to_static(&mut a, "192.168.1.50", "24", "192.168.1.1");
    choose(&mut a, "Apply");
    assert_eq!(a.network().unwrap().page_name(), "keep");
    assert_eq!(b.ipv4().method, "manual");
    assert!(b.pending());
    assert!(a.network().unwrap().keep_left() > 19.0);
    b.advance(Duration::from_secs(21));
    a.step(1.0 / 60.0);
    pump(&mut a);
    assert_eq!(a.network().unwrap().page_name(), "addressing");
    assert_eq!(b.ipv4(), Ipv4Settings::dhcp());
    assert_eq!(message(&a), "Went back to the previous settings");
}

#[test]
fn a_kept_static_address_stays_and_dhcp_applies_again_with_a_prompt() {
    let (mut a, b) = rig(FakeBackend::pi());
    to_static(&mut a, "192.168.1.50", "255.255.255.0", "192.168.1.1");
    choose(&mut a, "Apply");
    choose(&mut a, "Keep these settings");
    assert_eq!(message(&a), "Settings kept");
    assert_eq!(b.ipv4().addresses, "192.168.1.50/24");
    b.advance(Duration::from_secs(60));
    assert_eq!(b.ipv4().method, "manual");
    choose(&mut a, "Mode");
    choose(&mut a, "Apply");
    assert_eq!(a.network().unwrap().page_name(), "keep");
    choose(&mut a, "Go back to the old settings");
    assert_eq!(b.ipv4().method, "manual");
    assert_eq!(a.network().unwrap().page_name(), "addressing");
}

#[test]
fn a_bad_static_address_is_refused_before_anything_is_sent() {
    let (mut a, b) = rig(FakeBackend::pi());
    for (addr, gw, want) in [
        ("0.0.0.0", "192.168.1.1", "0.0.0.0"),
        ("192.168.1.255", "192.168.1.1", "broadcast"),
        ("192.168.1.50", "192.168.2.1", "same subnet"),
    ] {
        to_static(&mut a, addr, "24", gw);
        choose(&mut a, "Apply");
        assert!(message(&a).contains(want), "{addr}: {}", message(&a));
        assert!(b.sent().is_empty());
        a.press(Key::Back);
    }
}

#[test]
fn the_hostname_is_checked_then_sent() {
    let (mut a, b) = rig(FakeBackend::pi());
    choose(&mut a, "Device name");
    for _ in 0..8 {
        a.backspace();
    }
    a.type_text("bad name!");
    a.network_mut().unwrap().submit();
    assert!(a.network().unwrap().in_text_entry());
    assert!(b.sent().is_empty());
    for _ in 0..12 {
        a.backspace();
    }
    a.type_text("living-room");
    a.network_mut().unwrap().submit();
    pump(&mut a);
    assert_eq!(b.sent(), vec![Request::SetHostname("living-room".into())]);
    assert_eq!(value_of(&a, "Device name"), "living-room");
}

#[test]
fn the_connection_test_lists_each_step_with_a_result() {
    let (mut a, _) = rig(FakeBackend::pi());
    choose(&mut a, "Test connection");
    for _ in 0..20 {
        pump(&mut a);
    }
    assert_eq!(a.network().unwrap().page_name(), "test");
    for step in ["Link", "Address", "Router", "Name server"] {
        assert_eq!(value_of(&a, step), "OK", "{step}");
    }
}

#[test]
fn the_connection_test_names_the_broken_step() {
    let f = FakeBackend::pi();
    f.set_tcp_answers(false);
    let (mut a, _) = rig(f);
    choose(&mut a, "Test connection");
    assert_eq!(value_of(&a, "Link"), "OK");
    assert_eq!(value_of(&a, "Router"), "Failed");
}

#[test]
fn a_dead_network_says_so_on_top_and_in_the_test() {
    let f = FakeBackend::pi();
    f.set_unplugged();
    let b = Arc::new(f);
    let mut a = App::new();
    a.env.net_backend = b;
    a.set_network_probe(Box::new(SharedProbe::new(NetworkState::unplugged())));
    a.settle(2.0);
    a.open_network();
    pump(&mut a);
    choose(&mut a, "Test connection");
    assert_eq!(value_of(&a, "Link"), "Failed");
    let lines = a.network().unwrap().values();
    assert!(lines.iter().any(|(t, v)| t == "Link" && v == "Failed"));
}

#[test]
fn back_from_the_status_page_closes_the_screen() {
    let (mut a, _) = rig(FakeBackend::pi());
    a.press(Key::Back);
    a.step(1.0 / 60.0);
    assert!(a.network().is_none());
}

#[test]
fn network_is_a_row_in_settings_and_opens_the_screen() {
    let mut a = App::new();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.go_to_settings_row(tv_app::view_settings::Pref::Network);
    a.press(Key::Select);
    assert!(a.network().is_some());
}

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32) -> Framed {
    pump(a);
    for _ in 0..4 {
        a.settle(0.3);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
    }
    let p = a.paint(st, w, h);
    (st.r.measured_text_boxes(&p), p.panel_rects())
}

fn sizes() -> Vec<(f32, f32)> {
    let mut v = SIZES.to_vec();
    v.push((390.0, 844.0));
    v.push((1278.0, 1390.0));
    v
}

fn clean(a: &mut App, st: &mut Stage, w: f32, h: f32, what: &str, bad: &mut Vec<String>) {
    let (boxes, rects) = frames(a, st, w, h);
    for v in violations(&boxes, w, h, h) {
        bad.push(format!("{w}x{h} {what}: {v}"));
    }
    let rects: Vec<_> = rects.into_iter().filter(|r| r.w > 14.0).collect();
    for v in rect_violations(&boxes, &rects, w, h, h) {
        bad.push(format!("{w}x{h} {what}: {v}"));
    }
}

#[test]
fn every_network_page_fits_at_every_size_including_phone_width() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut bad = Vec::new();
    for (w, h) in sizes() {
        let (mut a, _) = rig(FakeBackend::pi());
        clean(&mut a, &mut st, w, h, "status", &mut bad);
        choose(&mut a, "Wi-Fi");
        clean(&mut a, &mut st, w, h, "wifi", &mut bad);
        choose(&mut a, "Hollow Oak");
        clean(&mut a, &mut st, w, h, "network", &mut bad);
        a.press(Key::Back);
        choose(&mut a, "Hollow Oak 5G");
        a.type_text("a long password with many characters in it");
        clean(&mut a, &mut st, w, h, "password", &mut bad);
        a.press(Key::Back);
        a.press(Key::Back);
        to_static(&mut a, "192.168.100.250", "24", "192.168.100.1");
        clean(&mut a, &mut st, w, h, "addressing", &mut bad);
        choose(&mut a, "Apply");
        clean(&mut a, &mut st, w, h, "keep", &mut bad);
        choose(&mut a, "Go back to the old settings");
        a.press(Key::Back);
        choose(&mut a, "Test connection");
        clean(&mut a, &mut st, w, h, "test", &mut bad);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_password_keyboard_fits_inside_a_phone_width_window() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let (mut a, _) = rig(FakeBackend::pi());
    choose(&mut a, "Wi-Fi");
    choose(&mut a, "Hollow Oak 5G");
    let (w, h) = (390.0, 844.0);
    let _ = frames(&mut a, &mut st, w, h);
    let kb = a.network().unwrap().keyboard().unwrap();
    let last = tv_core::setup::keyboard::action_row();
    for c in 0..kb.grid().rows()[last].len {
        let r = a.slot_rect(last, c).expect("action key drawn");
        assert!(
            r.x >= 0.0 && r.right() * a.env.layout.scale <= w + 1.0,
            "action {c} {r:?}"
        );
        assert!(
            r.bottom() * a.env.layout.scale <= h + 1.0,
            "action {c} bottom {r:?}"
        );
    }
}
