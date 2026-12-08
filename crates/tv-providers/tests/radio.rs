#![cfg(feature = "radio")]

mod common;

use std::fs;

use common::{FakeServer, Response, serve};
use tv_core::media::{MediaId, MediaKind};
use tv_core::provider::*;
use tv_core::provider_tests::{Fixture, run_blocking};
use tv_core::registry::{Config, MemoryCredentials, Registry};
use tv_providers::radio::Radio;

const STATIONS: &str = r#"[
 {"stationuuid":"u-1","name":"Night Jazz FM","url":"http://x/a","url_resolved":"http://stream.test/jazz.mp3","tags":"jazz,late night","country":"Ireland","favicon":"http://img.test/jazz.png","codec":"MP3"},
 {"stationuuid":"u-2","name":"Morning Classical","url":"http://stream.test/classical.aac","url_resolved":"","tags":"classical","country":"Germany","favicon":"","codec":"AAC"},
 {"stationuuid":"u-3","name":"Folk Hour","url":"https://stream.test/folk","url_resolved":"https://stream.test/folk","tags":"folk","country":"Ireland","favicon":"","codec":"MP3"},
 {"stationuuid":"u-4","name":"Not a stream","url":"rtsp://nope","url_resolved":"","tags":"","country":"","favicon":"","codec":""}
]"#;

fn directory() -> FakeServer {
    serve(|req| {
        let path = req.path.as_str();
        if path.starts_with("/json/stations/byuuid/") {
            let key = path.rsplit('/').next().unwrap();
            let all: serde_json::Value = serde_json::from_str(STATIONS).unwrap();
            let hit: Vec<_> = all
                .as_array()
                .unwrap()
                .iter()
                .filter(|s| s["stationuuid"] == key)
                .cloned()
                .collect();
            return Response::json(&serde_json::to_string(&hit).unwrap());
        }
        if path.starts_with("/json/stations/search") {
            if let Some(i) = path.find("name=") {
                let q = &path[i + 5..];
                let all: serde_json::Value = serde_json::from_str(STATIONS).unwrap();
                let hit: Vec<_> = all
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|s| {
                        s["name"]
                            .as_str()
                            .unwrap()
                            .to_lowercase()
                            .contains(&q.replace("%20", " "))
                    })
                    .cloned()
                    .collect();
                return Response::json(&serde_json::to_string(&hit).unwrap());
            }
            return Response::json(STATIONS);
        }
        Response::status(404)
    })
}

fn fixture(id: &str) -> Fixture {
    Fixture {
        search_query: "jazz".into(),
        search_hit_title: "Night Jazz FM".into(),
        details: vec![(MediaId::new(id, "u-1"), MediaKind::Music, false)],
        playable: MediaId::new(id, "u-2"),
        unplayable: None,
        missing: MediaId::new(id, "nope"),
        expect_kinds: vec![MediaKind::Music],
        live_channel: None,
    }
}

#[test]
fn radio_directory_passes_the_conformance_suite() {
    let server = directory();
    let p = Radio::from_directory("radio", "Radio", &server.base);
    run_blocking(&p, &fixture("radio"));
}

#[test]
fn directory_skips_stations_without_a_http_stream() {
    let server = directory();
    let p = Radio::from_directory("radio", "Radio", &server.base);
    let page = pollster::block_on(Provider::browse(&p).unwrap().section_items(
        &Ctx::default(),
        "stations",
        PageRequest::first(50),
    ))
    .unwrap();
    let titles: Vec<_> = page.items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["Night Jazz FM", "Morning Classical", "Folk Hour"]);
    assert_eq!(page.items[0].subtitle.as_deref(), Some("Ireland"));
}

#[test]
fn playback_url_is_the_resolved_stream_url() {
    let server = directory();
    let p = Radio::from_directory("radio", "Radio", &server.base);
    let ctx = Ctx::default();
    let jazz = pollster::block_on(
        Provider::playable(&p)
            .unwrap()
            .streams(&ctx, &MediaId::new("radio", "u-1")),
    )
    .unwrap();
    assert_eq!(jazz[0].url, "http://stream.test/jazz.mp3");
    assert_eq!(jazz[0].container.as_deref(), Some("mp3"));
    let classical = pollster::block_on(
        Provider::playable(&p)
            .unwrap()
            .streams(&ctx, &MediaId::new("radio", "u-2")),
    )
    .unwrap();
    assert_eq!(classical[0].url, "http://stream.test/classical.aac");
}

#[test]
fn directory_search_queries_the_server() {
    let server = directory();
    let p = Radio::from_directory("radio", "Radio", &server.base);
    let hits = pollster::block_on(Provider::search(&p).unwrap().search(
        &Ctx::default(),
        "classical",
        PageRequest::first(10),
    ))
    .unwrap();
    assert_eq!(hits.items.len(), 1);
    assert_eq!(hits.items[0].title, "Morning Classical");
}

#[test]
fn unreachable_directory_reports_offline() {
    let p = Radio::from_directory("radio", "Radio", "http://127.0.0.1:1");
    assert_eq!(
        pollster::block_on(Provider::health(&p, &Ctx::default())),
        Err(ProviderError::Refused)
    );
}

#[test]
fn directory_error_status_maps_to_a_typed_error() {
    let server = serve(|_| Response::status(429));
    let p = Radio::from_directory("radio", "Radio", &server.base);
    assert!(matches!(
        pollster::block_on(Provider::health(&p, &Ctx::default())),
        Err(ProviderError::RateLimited { .. })
    ));
}

fn list_file(tag: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("tvb-radio-{tag}-{}.m3u", std::process::id()));
    fs::write(
        &path,
        "#EXTM3U\n#EXTINF:-1 group-title=\"Jazz\",Night Jazz FM\nhttp://stream.test/jazz.mp3\nMorning Classical | http://stream.test/classical.aac | Classical\nFolk Hour | https://stream.test/folk | Folk\n",
    )
    .unwrap();
    path
}

#[test]
fn radio_list_file_passes_the_conformance_suite() {
    let path = list_file("conf");
    let p = Radio::from_file("radio", "Radio", &path);
    let jazz = {
        let page = pollster::block_on(Provider::browse(&p).unwrap().section_items(
            &Ctx::default(),
            "stations",
            PageRequest::first(10),
        ))
        .unwrap();
        page.items[0].id.clone()
    };
    let classical = pollster::block_on(Provider::browse(&p).unwrap().section_items(
        &Ctx::default(),
        "stations",
        PageRequest::first(10),
    ))
    .unwrap()
    .items[1]
        .id
        .clone();
    let fx = Fixture {
        search_query: "jazz".into(),
        search_hit_title: "Night Jazz FM".into(),
        details: vec![(jazz, MediaKind::Music, false)],
        playable: classical,
        unplayable: None,
        missing: MediaId::new("radio", "nope"),
        expect_kinds: vec![MediaKind::Music],
        live_channel: None,
    };
    run_blocking(&p, &fx);
    let _ = fs::remove_file(path);
}

#[test]
fn missing_list_file_reports_offline() {
    let p = Radio::from_file("radio", "Radio", "/nonexistent/tvbench.m3u");
    assert_eq!(
        pollster::block_on(Provider::health(&p, &Ctx::default())),
        Err(ProviderError::Offline)
    );
}

#[test]
fn registry_builds_radio_from_toml_with_a_path_or_a_url() {
    let path = list_file("reg");
    let toml = format!(
        "[[provider]]\nid='fm'\ntype='radio'\nname='My radio'\npath='{}'\n\n[[provider]]\nid='world'\ntype='radio'\nurl='http://127.0.0.1:1'\n\n[[provider]]\nid='empty'\ntype='radio'\n",
        path.display()
    );
    let cfg = Config::parse(&toml).unwrap();
    let mut r = Registry::new();
    tv_providers::register_all(&mut r);
    let failures = r.build(&cfg, &MemoryCredentials::default());
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].0, "empty");
    assert!(r.get("fm").is_some());
    assert!(r.get("world").is_some());
    assert_eq!(r.badge("fm"), "My radio");
    let _ = fs::remove_file(path);
}
