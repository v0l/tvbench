#![cfg(feature = "dlna")]

use std::net::UdpSocket;
use std::thread;
use std::time::{Duration, Instant};

use tv_providers::jellyfin::Flavor;
use tv_providers::lan::Route;
use tv_providers::mdns::{self, SERVICES};
use tv_providers::specs::sweep_with;

fn name(s: &str) -> Vec<u8> {
    let mut v = Vec::new();
    for l in s.split('.') {
        v.push(l.len() as u8);
        v.extend_from_slice(l.as_bytes());
    }
    v.push(0);
    v
}

fn answer(service: &str, instance: &str, port: u16) -> Vec<u8> {
    let full = format!("{instance}.{service}");
    let mut v = vec![0, 0, 0x84, 0, 0, 0, 0, 3, 0, 0, 0, 0];
    v.extend(name(service));
    v.extend_from_slice(&[0, 12, 0, 1, 0, 0, 0, 120]);
    let target = name(&full);
    v.extend_from_slice(&(target.len() as u16).to_be_bytes());
    v.extend(&target);
    v.extend(name(&full));
    v.extend_from_slice(&[0, 33, 0, 1, 0, 0, 0, 120]);
    let mut srv = vec![0, 0, 0, 0];
    srv.extend_from_slice(&port.to_be_bytes());
    srv.extend(name("den.local"));
    v.extend_from_slice(&(srv.len() as u16).to_be_bytes());
    v.extend(srv);
    v.extend(name("den.local"));
    v.extend_from_slice(&[0, 1, 0, 1, 0, 0, 0, 120, 0, 4, 127, 0, 0, 1]);
    v
}

fn asks_for(packet: &[u8], service: &str) -> bool {
    let wanted = name(service);
    packet.windows(wanted.len()).any(|w| w == wanted.as_slice())
}

#[test]
fn a_jellyfin_answering_the_mdns_question_is_found_and_labelled_with_its_route() {
    let responder = UdpSocket::bind("127.0.0.1:0").unwrap();
    let target = responder.local_addr().unwrap();
    responder
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let h = thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(4);
        let mut buf = [0u8; 512];
        let mut asked = Vec::new();
        while Instant::now() < end {
            let Ok((n, from)) = responder.recv_from(&mut buf) else {
                continue;
            };
            let q = &buf[..n];
            for s in SERVICES {
                if asks_for(q, s) && !asked.contains(&s) {
                    asked.push(s);
                }
            }
            if asks_for(q, "_jellyfin._tcp.local") {
                let _ = responder.send_to(&answer("_jellyfin._tcp.local", "Den", 8096), from);
            }
        }
        asked
    });
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let routes = vec![Route {
        bind: "127.0.0.1".parse().unwrap(),
        target,
    }];
    let s = sweep_with(Flavor::Jellyfin, silent.local_addr().unwrap(), Some(routes)).unwrap();
    assert_eq!(s.found.len(), 1);
    assert_eq!(s.found[0].label, "Den");
    assert_eq!(s.found[0].values["url"], "http://127.0.0.1:8096");
    assert_eq!(s.found_by, ["mDNS"]);
    let asked = h.join().unwrap();
    assert!(asked.contains(&"_jellyfin._tcp.local"), "{asked:?}");
    assert!(asked.contains(&"_emby._tcp.local"), "{asked:?}");

    let emby = sweep_with(Flavor::Emby, silent.local_addr().unwrap(), None).unwrap();
    assert!(emby.found.is_empty());
    let _ = mdns::GROUP;
}
