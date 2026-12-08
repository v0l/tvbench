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
        Err(ProviderError::Offline)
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
