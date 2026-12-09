#![cfg(feature = "dlna")]

mod common;

use std::net::UdpSocket;
use std::thread;
use std::time::Duration;

use common::{FakeServer, Request, Response, serve};
use tv_core::media::{MediaId, MediaKind};
use tv_core::provider::*;
use tv_core::provider_tests::{Fixture, run_blocking};
use tv_core::registry::{Config, MemoryCredentials, Registry};
use tv_providers::dlna::{Dlna, discover};

struct Obj {
    id: &'static str,
    parent: &'static str,
    class: &'static str,
    title: &'static str,
    url: &'static str,
    mime: &'static str,
}

const OBJECTS: [Obj; 9] = [
    Obj {
        id: "1",
        parent: "0",
        class: "object.container.storageFolder",
        title: "Music",
        url: "",
        mime: "",
    },
    Obj {
        id: "2",
        parent: "0",
        class: "object.container.storageFolder",
        title: "Videos",
        url: "",
        mime: "",
    },
    Obj {
        id: "a1",
        parent: "1",
        class: "object.container.album.musicAlbum",
        title: "Jazz Collection",
        url: "",
        mime: "",
    },
    Obj {
        id: "a2",
        parent: "1",
        class: "object.container.album.musicAlbum",
        title: "Quiet Strings",
        url: "",
        mime: "",
    },
    Obj {
        id: "t9",
        parent: "1",
        class: "object.item.audioItem.musicTrack",
        title: "Loose Track & Co",
        url: "/media/t9.flac",
        mime: "audio/flac",
    },
    Obj {
        id: "t1",
        parent: "a1",
        class: "object.item.audioItem.musicTrack",
        title: "Blue Hour",
        url: "/media/t1.mp3",
        mime: "audio/mpeg",
    },
    Obj {
        id: "t2",
        parent: "a1",
        class: "object.item.audioItem.musicTrack",
        title: "Late Train",
        url: "/media/t2.mp3",
        mime: "audio/mpeg",
    },
    Obj {
        id: "v1",
        parent: "2",
        class: "object.item.videoItem",
        title: "Harbour Film",
        url: "/media/v1.mkv",
        mime: "video/x-matroska",
    },
    Obj {
        id: "v2",
        parent: "2",
        class: "object.item.videoItem",
        title: "Salt Documentary",
        url: "/media/v2.mp4",
        mime: "video/mp4",
    },
];

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn children_of(id: &str) -> Vec<&'static Obj> {
    OBJECTS.iter().filter(|o| o.parent == id).collect()
}

fn didl(base: &str, objs: &[&Obj]) -> String {
    let mut s = String::from(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\">",
    );
    for o in objs {
        if o.class.starts_with("object.container") {
            s.push_str(&format!(
                "<container id=\"{}\" parentID=\"{}\" childCount=\"{}\" restricted=\"1\"><dc:title>{}</dc:title><upnp:class>{}</upnp:class></container>",
                o.id,
                o.parent,
                children_of(o.id).len(),
                esc(o.title),
                o.class
            ));
        } else {
            s.push_str(&format!(
                "<item id=\"{}\" parentID=\"{}\" restricted=\"1\"><dc:title>{}</dc:title><upnp:class>{}</upnp:class><res protocolInfo=\"http-get:*:{}:*\" duration=\"0:03:21.000\">{}{}</res></item>",
                o.id,
                o.parent,
                esc(o.title),
                o.class,
                o.mime,
                base,
                o.url
            ));
        }
    }
    s.push_str("</DIDL-Lite>");
    s
}

fn field(body: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let a = body.find(&open).map(|i| i + open.len()).unwrap_or(0);
    let b = body[a..]
        .find(&format!("</{name}>"))
        .map(|i| i + a)
        .unwrap_or(a);
    body[a..b].replace("&quot;", "\"").replace("&amp;", "&")
}

fn reply(action: &str, objs: &[&Obj], total: usize, base: &str) -> Response {
    Response::xml(&format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:{action}Response xmlns:u=\"urn:schemas-upnp-org:service:ContentDirectory:1\"><Result>{}</Result><NumberReturned>{}</NumberReturned><TotalMatches>{}</TotalMatches><UpdateID>1</UpdateID></u:{action}Response></s:Body></s:Envelope>",
        esc(&didl(base, objs)),
        objs.len(),
        total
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

fn handle(req: &Request, base: &str, searchable: bool) -> Response {
    if req.method == "GET" && req.path == "/desc.xml" {
        return Response::xml(
            "<root xmlns=\"urn:schemas-upnp-org:device-1-0\"><device><friendlyName>Attic Server</friendlyName><serviceList><service><serviceType>urn:schemas-upnp-org:service:ConnectionManager:1</serviceType><controlURL>/ctl/cm</controlURL></service><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>/ctl/cd</controlURL></service></serviceList></device></root>",
        );
    }
    if req.method != "POST" || req.path != "/ctl/cd" {
        return Response::status(404);
    }
    let action = req
        .headers
        .iter()
        .find(|(k, _)| k == "soapaction")
        .map(|(_, v)| v.trim_matches('"').rsplit('#').next().unwrap().to_string())
        .unwrap_or_default();
    let start: usize = field(&req.body, "StartingIndex").parse().unwrap_or(0);
    let count: usize = field(&req.body, "RequestedCount").parse().unwrap_or(0);
    match action.as_str() {
        "Browse" => {
            let id = field(&req.body, "ObjectID");
            let flag = field(&req.body, "BrowseFlag");
            if flag == "BrowseMetadata" {
                if id == "0" {
                    return reply("Browse", &[], 0, base);
                }
                return match OBJECTS.iter().find(|o| o.id == id) {
                    Some(o) => reply("Browse", &[o], 1, base),
                    None => fault(701),
                };
            }
            let all = children_of(&id);
            let page: Vec<&Obj> = all.iter().skip(start).take(count).copied().collect();
            reply("Browse", &page, all.len(), base)
        }
        "Search" if searchable => {
            let q = field(&req.body, "SearchCriteria");
            let needles: Vec<String> = q
                .split('"')
                .skip(1)
                .step_by(2)
                .map(|s| s.to_lowercase())
                .collect();
            let hits: Vec<&Obj> = OBJECTS
                .iter()
                .filter(|o| needles.iter().any(|n| o.title.to_lowercase().contains(n)))
                .collect();
            let page: Vec<&Obj> = hits.iter().skip(start).take(count).copied().collect();
            reply("Search", &page, hits.len(), base)
        }
        "Search" => fault(402),
        _ => Response::status(400),
    }
}

fn media_server(searchable: bool) -> FakeServer {
    let cell = std::sync::Arc::new(std::sync::OnceLock::<String>::new());
    let c2 = cell.clone();
    let s = serve(move |req| handle(req, c2.get().map(String::as_str).unwrap_or(""), searchable));
    let _ = cell.set(s.base.clone());
    s
}

fn fixture(id: &str) -> Fixture {
    Fixture {
        search_query: "jazz".into(),
        search_hit_title: "Jazz Collection".into(),
        details: vec![
            (MediaId::new(id, "a1"), MediaKind::Album, true),
            (MediaId::new(id, "v1"), MediaKind::Movie, false),
            (MediaId::new(id, "1"), MediaKind::Collection, true),
        ],
        playable: MediaId::new(id, "v1"),
        unplayable: Some(MediaId::new(id, "a1")),
        missing: MediaId::new(id, "nope"),
        expect_kinds: vec![MediaKind::Album, MediaKind::Movie, MediaKind::Track],
        live_channel: None,
    }
}

#[test]
fn dlna_passes_the_conformance_suite() {
    let server = media_server(true);
    let p = Dlna::at("attic", "Attic", &format!("{}/desc.xml", server.base));
    run_blocking(&p, &fixture("attic"));
}

#[test]
fn a_fuzzy_query_is_sent_as_loose_server_terms_and_ranked_locally() {
    let server = media_server(true);
    let p = Dlna::at("attic", "Attic", &format!("{}/desc.xml", server.base));
    let find = |q: &str| -> Vec<String> {
        pollster::block_on(Provider::search(&p).unwrap().search(
            &Ctx::default(),
            q,
            PageRequest::first(20),
        ))
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.title)
        .collect()
    };
    assert_eq!(find("collection jazz")[0], "Jazz Collection");
    assert!(
        find("collection jazz")
            .iter()
            .all(|t| t.to_lowercase().contains("jazz") || t.to_lowercase().contains("collection"))
    );
    assert_eq!(find("JAZZ")[0], "Jazz Collection");
    assert!(find("zzzzqqqq").is_empty());
}

#[test]
fn the_server_criteria_has_one_term_per_word() {
    assert_eq!(
        tv_providers::dlna::server_criteria("RÉT bbc 1"),
        "dc:title contains \"RÉT\" or dc:title contains \"bbc\" or dc:title contains \"ret\""
    );
}

#[test]
fn a_server_without_search_still_passes_with_search_returning_nothing() {
    let server = media_server(false);
    let p = Dlna::at("attic", "Attic", &format!("{}/desc.xml", server.base));
    let hits = pollster::block_on(Provider::search(&p).unwrap().search(
        &Ctx::default(),
        "jazz",
        PageRequest::first(10),
    ))
    .unwrap();
    assert!(hits.items.is_empty());
}

#[test]
fn tracks_stream_from_the_resource_url_with_the_container() {
    let server = media_server(true);
    let p = Dlna::at("attic", "Attic", &format!("{}/desc.xml", server.base));
    let s = pollster::block_on(
        Provider::playable(&p)
            .unwrap()
            .streams(&Ctx::default(), &MediaId::new("attic", "t9")),
    )
    .unwrap();
    assert_eq!(s[0].url, format!("{}/media/t9.flac", server.base));
    assert_eq!(s[0].container.as_deref(), Some("flac"));
    let d = pollster::block_on(
        Provider::details(&p)
            .unwrap()
            .details(&Ctx::default(), &MediaId::new("attic", "t9")),
    )
    .unwrap();
    assert_eq!(d.item.title, "Loose Track & Co");
    assert_eq!(d.item.runtime_secs, Some(201));
}

#[test]
fn sections_are_the_root_containers() {
    let server = media_server(true);
    let p = Dlna::at("attic", "Attic", &format!("{}/desc.xml", server.base));
    let s = pollster::block_on(Provider::browse(&p).unwrap().sections(&Ctx::default())).unwrap();
    let titles: Vec<_> = s.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Music", "Videos"]);
}

#[test]
fn unreachable_device_reports_offline() {
    let p = Dlna::at("x", "X", "http://127.0.0.1:1/desc.xml");
    assert_eq!(
        pollster::block_on(Provider::health(&p, &Ctx::default())),
        Err(ProviderError::Other("Cannot reach the device".into()))
    );
}

#[test]
fn a_device_without_content_directory_has_no_media_library() {
    let server = serve(|_| {
        Response::xml(
            "<root xmlns=\"urn:schemas-upnp-org:device-1-0\"><device><serviceList></serviceList></device></root>",
        )
    });
    let p = Dlna::at("x", "X", &format!("{}/desc.xml", server.base));
    assert_eq!(
        pollster::block_on(Provider::health(&p, &Ctx::default())),
        Err(ProviderError::Other(
            "This device has no media library".into()
        ))
    );
}

fn fake_ssdp(location: String) -> (String, thread::JoinHandle<()>) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap().to_string();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let h = thread::spawn(move || {
        let mut buf = [0u8; 1024];
        if let Ok((n, from)) = socket.recv_from(&mut buf) {
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.starts_with("M-SEARCH * HTTP/1.1"));
            assert!(req.contains("ssdp:discover"));
            assert!(req.contains("urn:schemas-upnp-org:device:MediaServer:1"));
            let resp = format!(
                "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nLOCATION: {location}\r\nST: urn:schemas-upnp-org:device:MediaServer:1\r\n\r\n"
            );
            let _ = socket.send_to(resp.as_bytes(), from);
        }
    });
    (addr, h)
}

#[test]
fn ssdp_discovery_finds_the_device_and_the_provider_uses_it() {
    let server = media_server(true);
    let location = format!("{}/desc.xml", server.base);
    let (addr, h) = fake_ssdp(location.clone());
    let found = discover(&addr, Duration::from_millis(600));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].location, location);
    h.join().unwrap();

    let (addr, h) = fake_ssdp(location);
    let p = Dlna::discovering("attic", "Attic", &addr, Duration::from_millis(600));
    assert_eq!(
        pollster::block_on(Provider::health(&p, &Ctx::default())),
        Ok(Health::Ok)
    );
    h.join().unwrap();
}

#[test]
fn discovery_with_no_answer_is_offline() {
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = silent.local_addr().unwrap().to_string();
    let p = Dlna::discovering("x", "X", &addr, Duration::from_millis(200));
    assert_eq!(
        pollster::block_on(Provider::health(&p, &Ctx::default())),
        Err(ProviderError::Other("Cannot reach the device".into()))
    );
}

#[test]
fn registry_builds_dlna_from_toml_with_a_url_or_discovery() {
    let server = media_server(true);
    let toml = format!(
        "[[provider]]\nid='attic'\ntype='dlna'\nname='Attic'\nurl='{}/desc.xml'\n\n[[provider]]\nid='any'\ntype='dlna'\n",
        server.base
    );
    let cfg = Config::parse(&toml).unwrap();
    let mut r = Registry::new();
    tv_providers::register_all(&mut r);
    assert!(r.build(&cfg, &MemoryCredentials::default()).is_empty());
    assert_eq!(r.badge("attic"), "Attic");
    let p = r.get("attic").unwrap();
    assert_eq!(
        pollster::block_on(p.health(&Ctx::default())),
        Ok(Health::Ok)
    );
}
