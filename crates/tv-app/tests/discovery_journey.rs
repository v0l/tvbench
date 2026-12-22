mod fake;

use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_core::registry::MemoryCredentials;
use tv_core::sources::Book;

const RECEIVER: &str = include_str!("../../tv-providers/tests/fixtures/dlna/marantz_nr1711.xml");

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-discover-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ssdp(locations: Vec<String>) -> (String, thread::JoinHandle<()>) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap().to_string();
    socket
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let h = thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(8);
        let mut buf = [0u8; 1024];
        while Instant::now() < end {
            let Ok((_, from)) = socket.recv_from(&mut buf) else {
                continue;
            };
            for l in &locations {
                let r = format!(
                    "HTTP/1.1 200 OK\r\nLOCATION: {l}\r\nST: urn:schemas-upnp-org:device:MediaServer:1\r\n\r\n"
                );
                let _ = socket.send_to(r.as_bytes(), from);
            }
        }
    });
    (addr, h)
}

fn wait_search_done(a: &mut App) {
    for _ in 0..1500 {
        a.step(1.0 / 60.0);
        if !a.sources_editor().is_some_and(|e| e.is_detecting()) {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("the search never finished");
}

fn open_add(a: &mut App) {
    let add_row = a.settings_provider_rows() - 1;
    for _ in 0..100 {
        let now = a.focused().unwrap().0;
        if now == add_row {
            break;
        }
        a.press(if now < add_row { Key::Down } else { Key::Up });
    }
    a.press(Key::Select);
    assert!(a.in_sources());
}

#[test]
fn add_by_address_finds_a_library_without_multicast() {
    tv_providers::lan::isolate(true);
    tv_providers::specs::set_ssdp_target(Some(("127.0.0.1:9".into(), Duration::from_millis(100))));
    let library = fake::dlna();
    let dir = temp("address");
    let creds = Arc::new(MemoryCredentials::default());
    let mut a = App::stress();
    a.book = Book::on_disk(dir.clone(), creds);
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    open_add(&mut a);
    wait_search_done(&mut a);
    let items = a.sources_editor().unwrap().pick_items();
    let at = items
        .iter()
        .position(|i| *i == tv_core::sources::editor::PickItem::Address)
        .expect("the Pick screen has an Add by address card");
    for _ in 0..at {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    a.type_text(library.base.trim_start_matches("http://"));
    a.sources_submit();
    a.wait_sources_idle();
    for _ in 0..600 {
        a.step(1.0 / 60.0);
        if a.sources_editor().unwrap().is_picking() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let ed = a.sources_editor().unwrap();
    assert!(ed.is_picking(), "{:?}", ed.stage);
    let found: Vec<_> = ed.detected().iter().filter(|d| d.kind == "dlna").collect();
    assert_eq!(found.len(), 1, "{:?}", ed.notice);
    assert!(found[0].found.values["url"].ends_with("/desc.xml"));
    assert_eq!(ed.selected(), 0, "focus lands on what the address found");
    let _ = std::fs::remove_dir_all(dir);
    tv_providers::specs::set_ssdp_target(None);
    tv_providers::lan::isolate(false);
}

#[test]
fn find_on_the_network_offers_the_library_and_not_the_receiver_then_adds_and_browses_it() {
    tv_providers::lan::isolate(true);
    let library = fake::dlna();
    let receiver = fake::serve(|r| {
        if r.path == "/receiver.xml" {
            fake::Response::xml(RECEIVER)
        } else {
            fake::Response::status(404)
        }
    });
    let (addr, h) = ssdp(vec![
        format!("{}/receiver.xml", receiver.base),
        format!("{}/desc.xml", library.base),
    ]);
    tv_providers::specs::set_ssdp_target(Some((addr, Duration::from_millis(1500))));

    let dir = temp("journey");
    let creds = Arc::new(MemoryCredentials::default());
    let mut a = App::stress();
    a.book = Book::on_disk(dir.clone(), creds);
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    open_add(&mut a);

    let status = a.sources_editor().unwrap().search_status();
    assert!(status.starts_with("Searching... found 0 of "), "{status}");
    for kind in ["Jellyfin", "Emby", "DLNA", "Tuner"] {
        assert!(status.contains(kind), "{kind} missing from {status}");
    }

    wait_search_done(&mut a);
    let ed = a.sources_editor().unwrap();
    let labels: Vec<String> = ed
        .detected()
        .iter()
        .map(|d| d.found.label.clone())
        .collect();
    assert_eq!(labels, ["Attic"], "only the library is offered");
    let summary = ed.search_summary().join("\n");
    assert!(
        summary.contains("Marantz NR1711: no media library"),
        "{summary}"
    );
    assert!(
        summary.contains("DLNA server: 2 answered, 1 offered, 1 rejected"),
        "{summary}"
    );

    a.press(Key::Left);
    a.press(Key::Select);
    a.wait_sources_idle();
    a.settle(0.3);
    assert!(
        !a.in_sources(),
        "the detected card is added after its check: {:?} {:?} {:?}",
        a.sources_stage(),
        a.sources_editor().map(|e| &e.test),
        a.sources_editor().map(|e| &e.notice)
    );
    let toml = tv_core::store::export_toml(&dir, false).unwrap();
    assert!(toml.contains("type = \"dlna\""), "{toml}");
    assert!(!toml.contains("receiver.xml"), "{toml}");

    a.open_home();
    let titles = a.home_row_titles();
    assert!(titles.iter().any(|t| t.starts_with("Attic")), "{titles:?}");

    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    open_add(&mut a);
    wait_search_done(&mut a);
    assert!(
        a.sources_editor().unwrap().detected().is_empty(),
        "a saved library is not offered twice"
    );
    a.press(Key::Back);
    a.settle(0.3);
    assert!(!a.in_sources(), "Back leaves the Add flow");

    tv_providers::specs::set_ssdp_target(None);
    tv_providers::lan::isolate(false);
    let _ = std::fs::remove_dir_all(dir);
    drop(h);
}
