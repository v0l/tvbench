#![cfg(feature = "iptv")]

mod common;

use common::{Response, serve};
use tv_core::media::{MediaId, MediaKind};
use tv_core::provider::*;
use tv_core::provider_tests::{Fixture, run_blocking};
use tv_core::registry::{Config, MemoryCredentials, Registry};
use tv_providers::iptv::Iptv;

const PLAYLIST: &str = "#EXTM3U
#EXTINF:-1 tvg-id=\"10847.6963\" tvg-chno=\"1\" group-title=\"tv\",BBC One NI HD
http://box:8875/?freq=10847&pids=0,17,18,5300
#EXTINF:-1 tvg-id=\"10847.6972\" tvg-chno=\"2\" group-title=\"tv\",CBBC HD
http://box:8875/?freq=10847&pids=0,17,18,5600
#EXTINF:-1 tvg-id=\"10847.6985\" tvg-chno=\"3\" group-title=\"radio\",BBC R Scot
http://box:8875/?freq=10847&pids=0,17,18,6007
";

fn guide() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let stamp = |t: i64| {
        let s = t.rem_euclid(86_400);
        let days = t.div_euclid(86_400);
        let (y, m, d) = civil(days);
        format!(
            "{y:04}{m:02}{d:02}{:02}{:02}{:02} +0000",
            s / 3600,
            (s / 60) % 60,
            s % 60
        )
    };
    format!(
        "<tv><programme start=\"{}\" stop=\"{}\" channel=\"10847.6963\"><title>Earlier</title></programme>\
<programme start=\"{}\" stop=\"{}\" channel=\"10847.6963\"><title>Now Show</title></programme>\
<programme start=\"{}\" stop=\"{}\" channel=\"10847.6963\"><title>Next Show</title></programme>\
<programme start=\"{}\" stop=\"{}\" channel=\"10847.6972\"><title>Cartoons</title></programme></tv>",
        stamp(now - 7200),
        stamp(now - 1800),
        stamp(now - 1800),
        stamp(now + 1800),
        stamp(now + 1800),
        stamp(now + 5400),
        stamp(now - 600),
        stamp(now + 600),
    )
}

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn server() -> common::FakeServer {
    let guide = guide();
    serve(move |req| match req.path.as_str() {
        "/playlist.m3u" => Response {
            status: 200,
            content_type: "audio/x-mpegurl",
            body: PLAYLIST.to_string(),
        },
        "/guide.xml" => Response {
            status: 200,
            content_type: "text/xml",
            body: guide.clone(),
        },
        _ => Response::status(404),
    })
}

fn provider(server: &common::FakeServer) -> Iptv {
    Iptv::new(
        "sat",
        "Satellite",
        &format!("{}/playlist.m3u", server.base),
        Some(&format!("{}/guide.xml", server.base)),
    )
}

fn first_channel(p: &Iptv) -> MediaId {
    let c = pollster::block_on(Provider::live(p).unwrap().channels(&Ctx::default())).unwrap();
    c[0].item.id.clone()
}

#[test]
fn search_folds_spacing_numbers_typos_and_suggests() {
    let s = server();
    let p = provider(&s);
    let ctx = Ctx::default();
    let find = |q: &str| -> Vec<String> {
        pollster::block_on(Provider::search(&p).unwrap().search(&ctx, q, PageRequest::first(20)))
            .unwrap()
            .items
            .into_iter()
            .map(|i| i.title)
            .collect()
    };
    assert_eq!(find("bbc 1"), vec!["BBC One NI HD"]);
    assert_eq!(find("bbcone"), vec!["BBC One NI HD"]);
    assert_eq!(find("cbbc")[0], "CBBC HD");
    assert_eq!(find("bbcc one"), vec!["BBC One NI HD"]);
    assert!(find("xyz").is_empty());
    let names = pollster::block_on(Provider::search(&p).unwrap().names(&ctx));
    assert_eq!(names.len(), 3);
    assert_eq!(
        tv_core::text_match::closest("bbc on", names),
        Some("BBC One NI HD".to_string())
    );
}

#[test]
fn the_playlist_passes_the_conformance_suite() {
    let s = server();
    let p = provider(&s);
    let one = first_channel(&p);
    let fx = Fixture {
        search_query: "cbbc".into(),
        search_hit_title: "CBBC HD".into(),
        details: vec![(one.clone(), MediaKind::Channel, false)],
        playable: one.clone(),
        unplayable: None,
        missing: MediaId::new("sat", "nope"),
        expect_kinds: vec![MediaKind::Channel],
        live_channel: Some(one),
    };
    run_blocking(&p, &fx);
}

#[test]
fn channels_keep_playlist_order_and_numbers() {
    let s = server();
    let p = provider(&s);
    let c = pollster::block_on(Provider::live(&p).unwrap().channels(&Ctx::default())).unwrap();
    let names: Vec<_> = c.iter().map(|c| c.item.title.clone()).collect();
    assert_eq!(names, vec!["BBC One NI HD", "CBBC HD", "BBC R Scot"]);
    assert_eq!(c[1].number.as_deref(), Some("2"));
    assert!(c.iter().all(|c| c.item.is_live()));
}

#[test]
fn the_guide_is_matched_by_tvg_id_and_sorted() {
    let s = server();
    let p = provider(&s);
    let one = first_channel(&p);
    let g = pollster::block_on(Provider::live(&p).unwrap().guide(&Ctx::default(), &one)).unwrap();
    let titles: Vec<_> = g.iter().map(|p| p.title.as_str()).collect();
    assert_eq!(titles, vec!["Earlier", "Now Show", "Next Show"]);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let current = g
        .iter()
        .find(|p| p.start_secs <= now && now < p.end_secs)
        .unwrap();
    assert_eq!(current.title, "Now Show");
}

#[test]
fn the_background_guide_worker_leaves_an_xmltv_guide_alone() {
    let s = server();
    let p = provider(&s);
    let one = first_channel(&p);
    let live = Provider::live(&p).unwrap();
    let ctx = Ctx::default();
    let before = pollster::block_on(live.guide(&ctx, &one)).unwrap();
    assert!(!before.is_empty());
    assert_eq!(
        pollster::block_on(live.background_guide_step(&ctx, &[])),
        Err(ProviderError::Unsupported)
    );
    assert_eq!(
        pollster::block_on(live.now_next_here(&ctx, &one)),
        Err(ProviderError::Unsupported)
    );
    assert_eq!(pollster::block_on(live.guide(&ctx, &one)).unwrap(), before);
}

#[test]
fn a_channel_without_guide_data_has_an_empty_guide() {
    let s = server();
    let p = provider(&s);
    let c = pollster::block_on(Provider::live(&p).unwrap().channels(&Ctx::default())).unwrap();
    let radio = c.iter().find(|c| c.item.title == "BBC R Scot").unwrap();
    let g = pollster::block_on(
        Provider::live(&p)
            .unwrap()
            .guide(&Ctx::default(), &radio.item.id),
    )
    .unwrap();
    assert!(g.is_empty());
}

#[test]
fn streams_are_live_and_use_the_playlist_url() {
    let s = server();
    let p = provider(&s);
    let one = first_channel(&p);
    let st = pollster::block_on(
        Provider::playable(&p)
            .unwrap()
            .streams(&Ctx::default(), &one),
    )
    .unwrap();
    assert!(st[0].live);
    assert!(st[0].url.contains("pids=0,17,18,5300"));
    assert_eq!(st[0].resume_secs, 0);
}

#[test]
fn an_unreachable_playlist_reports_offline() {
    let p = Iptv::new("sat", "Satellite", "http://127.0.0.1:1/playlist.m3u", None);
    assert_eq!(
        pollster::block_on(Provider::health(&p, &Ctx::default())),
        Err(ProviderError::Refused)
    );
}

#[test]
fn the_registry_builds_iptv_from_toml_and_a_missing_url_is_reported() {
    let s = server();
    let toml = format!(
        "[[provider]]\nid='sat'\ntype='iptv'\nname='Satellite'\nurl='{}/playlist.m3u'\npath='{}/guide.xml'\n",
        s.base, s.base
    );
    let mut r = Registry::new();
    tv_providers::register_all(&mut r);
    let cfg = Config::parse(&toml).unwrap();
    assert!(r.build(&cfg, &MemoryCredentials::default()).is_empty());
    let rows = pollster::block_on(r.merged_rows(&Ctx::default()));
    assert!(rows.iter().any(|m| m.title == "Live TV"));

    let mut r = Registry::new();
    tv_providers::register_all(&mut r);
    let bad = Config::parse("[[provider]]\nid='x'\ntype='iptv'\n").unwrap();
    let failures = r.build(&bad, &MemoryCredentials::default());
    assert_eq!(failures.len(), 1);
    assert!(failures[0].1.to_string().contains("url"));
}

fn endless(
    rate_pause: Option<std::time::Duration>,
) -> (String, std::sync::Arc<std::sync::atomic::AtomicBool>) {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicBool, Ordering};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let flag = flag.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                if s.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\n\r\n")
                    .is_err()
                {
                    return;
                }
                let chunk = vec![b'a'; 65_536];
                while !flag.load(Ordering::SeqCst) {
                    let sent = match rate_pause {
                        Some(p) => {
                            std::thread::sleep(p);
                            s.write_all(b"a")
                        }
                        None => s.write_all(&chunk),
                    };
                    if sent.is_err() {
                        return;
                    }
                }
            });
        }
    });
    (base, stop)
}

fn stop(flag: &std::sync::atomic::AtomicBool) {
    flag.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[test]
fn an_endless_playlist_stops_at_the_cap_with_a_clear_error() {
    let (base, flag) = endless(None);
    let p = Iptv::new("sat", "Satellite", &format!("{base}/p.m3u"), None);
    let started = std::time::Instant::now();
    let err = pollster::block_on(Provider::health(&p, &Ctx::default())).unwrap_err();
    stop(&flag);
    let ProviderError::Other(text) = err else {
        panic!("{err:?}")
    };
    assert!(text.contains("playlist is larger than 8 MiB"), "{text}");
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

#[test]
fn an_endless_guide_stops_at_the_cap_with_a_clear_error() {
    let s = server();
    let (base, flag) = endless(None);
    let p = Iptv::new(
        "sat",
        "Satellite",
        &format!("{}/playlist.m3u", s.base),
        Some(&format!("{base}/g.xml")),
    );
    let one = first_channel(&p);
    let err =
        pollster::block_on(Provider::live(&p).unwrap().guide(&Ctx::default(), &one)).unwrap_err();
    stop(&flag);
    let ProviderError::Other(text) = err else {
        panic!("{err:?}")
    };
    assert!(text.contains("guide is larger than 128 MiB"), "{text}");
}

#[test]
fn a_trickling_body_hits_the_deadline() {
    let (base, flag) = endless(Some(std::time::Duration::from_millis(50)));
    let p = Iptv::new("sat", "Satellite", &format!("{base}/p.m3u"), None)
        .with_deadline(std::time::Duration::from_secs(1));
    let started = std::time::Instant::now();
    let err = pollster::block_on(Provider::health(&p, &Ctx::default())).unwrap_err();
    stop(&flag);
    assert_eq!(err, ProviderError::Timeout);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn a_local_file_over_the_cap_is_refused() {
    let path = std::env::temp_dir().join(format!("tvb-big-{}.m3u", std::process::id()));
    let f = std::fs::File::create(&path).unwrap();
    f.set_len(tv_providers::iptv::PLAYLIST_CAP + 1).unwrap();
    let p = Iptv::new("sat", "Satellite", path.to_str().unwrap(), None);
    let err = pollster::block_on(Provider::health(&p, &Ctx::default())).unwrap_err();
    let _ = std::fs::remove_file(&path);
    assert!(matches!(err, ProviderError::Other(t) if t.contains("larger than 8 MiB")));
}

#[test]
fn playlist_credentials_live_in_the_credential_store_and_still_fetch() {
    use tv_core::registry::CredentialStore;
    use tv_core::sources::Book;
    let s = serve(|req| {
        if req.path.starts_with("/get.php?username=bob&password=pw1") {
            Response {
                status: 200,
                content_type: "audio/x-mpegurl",
                body: PLAYLIST.to_string(),
            }
        } else {
            Response::status(403)
        }
    });
    let secret_url = format!("{}/get.php?username=bob&password=pw1", s.base);
    let creds = std::sync::Arc::new(MemoryCredentials::default());
    let mut book = Book::in_memory(Config::default(), creds.clone());
    let spec = tv_providers::specs::iptv_spec();
    let mut values = spec.defaults();
    values.insert("name".into(), "Box".into());
    values.insert("url".into(), secret_url.clone());
    let (config, id) = book.add(&spec, &values).unwrap();
    let toml = config.to_toml();
    assert!(!toml.contains("bob") && !toml.contains("pw1"), "{toml}");
    assert!(toml.contains(&s.base));
    assert_eq!(
        creds.get(&format!("{id}.url")).as_deref(),
        Some(secret_url.as_str())
    );

    let mut r = Registry::new();
    tv_providers::register_all(&mut r);
    assert!(r.build(&config, &*creds).is_empty());
    let rows = pollster::block_on(r.merged_rows(&Ctx::default()));
    assert!(rows.iter().any(|m| m.title == "Live TV"));

    values.insert("url".into(), s.base.clone());
    let kept = book.edit(&spec, &id, &values).unwrap();
    assert_eq!(kept.providers[0].url.as_deref(), Some(s.base.as_str()));
    assert_eq!(
        creds.get(&format!("{id}.url")).as_deref(),
        Some(secret_url.as_str())
    );

    values.insert("url".into(), "http://127.0.0.1:9".into());
    let edited = book.edit(&spec, &id, &values).unwrap();
    assert_eq!(
        edited.providers[0].url.as_deref(),
        Some("http://127.0.0.1:9")
    );
    assert_eq!(creds.get(&format!("{id}.url")), None);

    book.remove(&id).unwrap();
}

#[test]
fn error_text_for_a_credential_url_shows_only_the_host() {
    let shown = tv_providers::specs::error_text(&ProviderError::Other(
        "cannot open http://bob:pw1@h.example/get.php?username=bob&password=pw1".into(),
    ));
    assert_eq!(shown, "cannot open http://h.example");
}
