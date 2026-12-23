#![cfg(feature = "dlna")]

mod common;

use std::net::UdpSocket;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use common::{Request, Response, serve};
use tv_core::provider::*;
use tv_providers::dlna::{self, Dlna};
use tv_providers::dlna_scan::survey;
use tv_providers::lan::{Route, routes_for};

const SATIP_XML: &str = include_str!("fixtures/dlna/minisatip.xml");
const MARANTZ_XML: &str = include_str!("fixtures/dlna/marantz_nr1711.xml");

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn browse_reply(count: usize) -> Response {
    let didl = if count == 0 {
        String::new()
    } else {
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\"><container id=\"1\" parentID=\"0\" childCount=\"2\" restricted=\"1\"><dc:title>Movies</dc:title><upnp:class>object.container.storageFolder</upnp:class></container></DIDL-Lite>".to_string()
    };
    Response::xml(&format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:BrowseResponse xmlns:u=\"urn:schemas-upnp-org:service:ContentDirectory:1\"><Result>{}</Result><NumberReturned>{count}</NumberReturned><TotalMatches>{count}</TotalMatches><UpdateID>1</UpdateID></u:BrowseResponse></s:Body></s:Envelope>",
        escape(&didl)
    ))
}

fn fault(code: u16) -> Response {
    Response {
        status: 500,
        content_type: "text/xml",
        body: format!(
            "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><s:Fault><detail><UPnPError><errorCode>{code}</errorCode></UPnPError></detail></s:Fault></s:Body></s:Envelope>"
        ),
    }
}

fn media_server_xml(name: &str, control: &str) -> String {
    format!(
        "<root xmlns=\"urn:schemas-upnp-org:device-1-0\"><device><deviceType>urn:schemas-upnp-org:device:MediaServer:1</deviceType><friendlyName>{name}</friendlyName><manufacturer>Acme</manufacturer><modelName>Vault 3</modelName><serviceList><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>{control}</controlURL></service></serviceList></device></root>"
    )
}

fn lan_handler(req: &Request) -> Response {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/library.xml") => Response::xml(&media_server_xml("Attic Library", "/ctl/ok")),
        ("GET", "/empty.xml") => Response::xml(&media_server_xml("Bare Box", "/ctl/empty")),
        ("GET", "/refuses.xml") => Response::xml(&media_server_xml("Locked Box", "/ctl/401")),
        ("GET", "/receiver.xml") => Response::xml(MARANTZ_XML),
        ("GET", "/satip.xml") => Response::xml(SATIP_XML),
        ("GET", "/broken.xml") => Response::xml("<root><device>"),
        ("GET", "/slow.xml") => {
            tv_wait::until("the survey to give up on the slow box", || {
                SURVEYED.load(Ordering::SeqCst)
            });
            Response::xml(&media_server_xml("Slow Box", "/ctl/ok"))
        }
        ("POST", "/ctl/ok") => browse_reply(1),
        ("POST", "/ctl/empty") => browse_reply(0),
        ("POST", "/ctl/401") => fault(401),
        ("POST", "/ctl/402") => fault(402),
        ("POST", "/ctl/602") => fault(602),
        ("POST", "/ctl/garbage") => Response::xml("this is not soap"),
        _ => Response::status(404),
    }
}

static SURVEYED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn ssdp_responder(
    locations: Vec<String>,
    ignore_first: usize,
) -> (String, Arc<AtomicUsize>, thread::JoinHandle<()>) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap().to_string();
    socket
        .set_read_timeout(Some(Duration::from_millis(400)))
        .unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let counter = seen.clone();
    let h = thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(6);
        let mut buf = [0u8; 1024];
        while Instant::now() < end {
            let Ok((n, from)) = socket.recv_from(&mut buf) else {
                continue;
            };
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.contains("MX: 2"), "{req}");
            let nth = counter.fetch_add(1, Ordering::SeqCst) + 1;
            if nth <= ignore_first {
                continue;
            }
            for l in &locations {
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nLOCATION: {l}\r\nST: urn:schemas-upnp-org:device:MediaServer:1\r\n\r\n"
                );
                let _ = socket.send_to(resp.as_bytes(), from);
            }
        }
    });
    (addr, seen, h)
}

fn dlna_at(server: &common::FakeServer, path: &str) -> Dlna {
    Dlna::at("x", "X", &format!("{}{path}", server.base))
}

fn health(p: &Dlna) -> Result<Health, ProviderError> {
    pollster::block_on(Provider::health(p, &Ctx::default()))
}

fn message(e: ProviderError) -> String {
    match e {
        ProviderError::Other(m) => m,
        other => panic!("not a plain message: {other:?}"),
    }
}

#[test]
fn only_the_library_is_offered_and_every_rejection_says_why() {
    let server = serve(lan_handler);
    let b = &server.base;
    let locations = [
        "library", "receiver", "satip", "broken", "slow", "empty", "refuses",
    ]
    .iter()
    .map(|n| format!("{b}/{n}.xml"))
    .collect();
    let (addr, _, h) = ssdp_responder(locations, 0);
    let s = survey(&addr, Duration::from_millis(1200));
    SURVEYED.store(true, Ordering::SeqCst);
    assert_eq!(s.answered, 7);
    let mut names: Vec<&str> = s.libraries.iter().map(|d| d.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Attic Library", "Bare Box"]);
    assert_eq!(
        s.libraries
            .iter()
            .find(|d| d.name == "Attic Library")
            .unwrap()
            .detail(),
        "Acme Vault 3, 127.0.0.1"
    );
    assert_eq!(s.tuners.len(), 1);
    assert_eq!(s.tuners[0].name, "minisatip");
    let why = |who: &str| -> String {
        s.rejected
            .iter()
            .find(|(n, _)| n == who)
            .unwrap_or_else(|| panic!("{who} missing from {:?}", s.rejected))
            .1
            .clone()
    };
    assert_eq!(why("Marantz NR1711"), "This device has no media library");
    assert_eq!(
        why("Locked Box"),
        "The server refused to list its content (UPnP error 401: invalid action)"
    );
    assert!(
        s.rejected
            .iter()
            .any(|(_, w)| w == "Cannot reach the device"),
        "{:?}",
        s.rejected
    );
    assert!(
        s.rejected
            .iter()
            .any(|(_, w)| w == "The device description could not be read"),
        "{:?}",
        s.rejected
    );
    let sweep = s.into_sweep();
    assert_eq!(sweep.found.len(), 2);
    assert!(sweep.found.iter().any(|f| f.label == "Attic Library"));
    assert!(
        sweep
            .rejected
            .contains(&"Marantz NR1711: no media library".to_string()),
        "{:?}",
        sweep.rejected
    );
    h.join().unwrap();
}

#[test]
fn a_responder_that_drops_the_first_packets_is_still_found() {
    let server = serve(lan_handler);
    let (addr, seen, h) = ssdp_responder(vec![format!("{}/library.xml", server.base)], 3);
    let found = dlna::discover(&addr, Duration::from_millis(1500));
    assert_eq!(found.len(), 1);
    assert!(seen.load(Ordering::SeqCst) >= 4, "sent in retries");
    h.join().unwrap();
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "macOS has one loopback address")]
fn every_interface_sends_its_own_search() {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let target = socket.local_addr().unwrap();
    socket
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let h = thread::spawn(move || {
        let mut sources = Vec::new();
        let mut buf = [0u8; 1024];
        let end = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < end {
            if let Ok((_, from)) = socket.recv_from(&mut buf) {
                let ip = from.ip().to_string();
                if !sources.contains(&ip) {
                    sources.push(ip);
                }
                let _ = socket.send_to(
                    b"HTTP/1.1 200 OK\r\nLOCATION: http://127.0.0.1:1/d.xml\r\n\r\n",
                    from,
                );
            }
        }
        sources.sort();
        sources
    });
    let routes = vec![
        Route {
            bind: "127.0.0.1".parse().unwrap(),
            target,
        },
        Route {
            bind: "127.0.0.2".parse().unwrap(),
            target,
        },
    ];
    let found = dlna::discover_on(&routes, Duration::from_millis(1200));
    assert_eq!(found.len(), 1, "the same device on two interfaces is one");
    assert_eq!(h.join().unwrap(), ["127.0.0.1", "127.0.0.2"]);
}

#[test]
fn multicast_search_goes_out_on_every_interface() {
    let m = "239.255.255.250:1900".parse().unwrap();
    let ifaces = [
        tv_providers::lan::Iface {
            addr: "10.1.0.5".parse().unwrap(),
            broadcast: "10.1.0.255".parse().unwrap(),
        },
        tv_providers::lan::Iface {
            addr: "10.2.0.5".parse().unwrap(),
            broadcast: "10.2.0.255".parse().unwrap(),
        },
    ];
    let binds: Vec<String> = routes_for(m, &ifaces)
        .iter()
        .map(|r| r.bind.to_string())
        .collect();
    assert_eq!(binds, ["10.1.0.5", "10.2.0.5"]);
}

#[test]
fn a_device_without_a_library_says_so() {
    let server = serve(lan_handler);
    let p = dlna_at(&server, "/receiver.xml");
    assert_eq!(
        message(health(&p).unwrap_err()),
        "This device has no media library"
    );
}

#[test]
fn refusals_name_the_upnp_error_and_its_meaning() {
    let server = serve(lan_handler);
    for (code, meaning) in [
        ("401", "invalid action"),
        ("402", "invalid arguments"),
        ("602", "action not implemented"),
    ] {
        let path = format!("/{code}.xml");
        let ctl = format!("/ctl/{code}");
        let s2 = serve(move |r| {
            if r.method == "GET" {
                Response::xml(&media_server_xml("Locked", &ctl))
            } else {
                lan_handler(r)
            }
        });
        let _ = &server;
        let p = Dlna::at("x", "X", &format!("{}{path}", s2.base));
        let m = message(health(&p).unwrap_err());
        assert_eq!(
            m,
            format!("The server refused to list its content (UPnP error {code}: {meaning})")
        );
    }
}

#[test]
fn a_garbled_browse_answer_is_reported_as_unanswered() {
    let s = serve(|r| {
        if r.method == "GET" {
            Response::xml(&media_server_xml("Odd", "/ctl/garbage"))
        } else {
            lan_handler(r)
        }
    });
    let p = Dlna::at("x", "X", &format!("{}/d.xml", s.base));
    assert_eq!(
        message(health(&p).unwrap_err()),
        "The device did not answer the browse request"
    );
}

#[test]
fn a_closed_port_is_cannot_reach_the_device() {
    let p = Dlna::at("x", "X", "http://127.0.0.1:1/desc.xml");
    assert_eq!(message(health(&p).unwrap_err()), "Cannot reach the device");
}

#[test]
fn a_healthy_library_passes_the_browse_check() {
    let server = serve(lan_handler);
    assert_eq!(health(&dlna_at(&server, "/library.xml")), Ok(Health::Ok));
}

#[test]
fn the_real_replies_of_the_two_lan_devices_are_not_libraries() {
    let server = serve(lan_handler);
    let b = &server.base;
    let (addr, _, h) = ssdp_responder(
        vec![format!("{b}/satip.xml"), format!("{b}/receiver.xml")],
        0,
    );
    let s = survey(&addr, Duration::from_millis(800));
    assert!(s.libraries.is_empty());
    assert_eq!(s.tuners.len(), 1);
    assert_eq!(
        s.rejected,
        [(
            "Marantz NR1711".to_string(),
            "This device has no media library".to_string()
        )]
    );
    h.join().unwrap();
}
