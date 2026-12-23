#![cfg(target_os = "linux")]

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

use tv_providers::lan::{self, Route};

fn open_descriptors() -> usize {
    std::fs::read_dir("/proc/self/fd").unwrap().count()
}

fn responder() -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    thread::spawn(move || {
        let mut buf = [0u8; 256];
        while let Ok((_, from)) = socket.recv_from(&mut buf) {
            let _ = socket.send_to(b"here", from);
        }
    });
    addr
}

fn settle_to(baseline: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while open_descriptors() > baseline && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn restarting_a_search_on_every_key_press_keeps_one_search_of_sockets_open() {
    let target = responder();
    let interfaces = 3;
    let sends = 3;
    let routes: Vec<Route> = (0..interfaces)
        .map(|_| Route {
            bind: Ipv4Addr::LOCALHOST,
            target,
        })
        .collect();
    let payloads: Vec<Vec<u8>> = (0..sends).map(|i| vec![i as u8]).collect();
    let baseline = open_descriptors();
    let bound = baseline + interfaces;
    let mut peak = baseline;
    for _ in 0..200 {
        let search = lan::begin_search();
        let routes = routes.clone();
        let payloads = payloads.clone();
        thread::spawn(move || {
            search.run(|| {
                lan::exchange(
                    &routes,
                    &payloads,
                    Duration::from_millis(1500),
                    Duration::from_millis(100),
                    3,
                )
            })
        });
        thread::sleep(Duration::from_millis(4));
        peak = peak.max(open_descriptors());
    }
    lan::cancel_searches();
    let deadline = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < deadline && open_descriptors() > baseline {
        peak = peak.max(open_descriptors());
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        peak <= bound,
        "peak {peak} open descriptors, bound {bound} (baseline {baseline})"
    );
    settle_to(baseline);
    assert_eq!(open_descriptors(), baseline);
}
