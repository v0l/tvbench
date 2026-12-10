#![cfg(all(feature = "emby", feature = "metadata"))]

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use common::{Request, Response, serve};
use serde_json::json;
use tv_core::media::{ImageKind, MediaId};
use tv_core::metadata::Mode;
use tv_core::metadata::enricher::{Enricher, set_mode};
use tv_core::metadata::wrapper::Enriched;
use tv_core::provider::*;
use tv_providers::jellyfin::{Flavor, Jellyfin};
use tv_providers::tmdb::Tmdb;

const TOKEN: &str = "tok";

fn emby_server() -> common::FakeServer {
    serve(move |req: &Request| {
        let path = req.path.split('?').next().unwrap();
        let Some(path) = path.strip_prefix("/emby") else {
            return Response::status(404);
        };
        if path == "/System/Info/Public" {
            return Response::json("{}");
        }
        if path == "/Users/AuthenticateByName" {
            return Response::json(&format!(
                "{{\"AccessToken\":\"{TOKEN}\",\"User\":{{\"Id\":\"u1\"}}}}"
            ));
        }
        let movie = json!({
            "Id": "m1", "Type": "Movie", "Name": "Harbour Film",
            "Overview": "The server's own plot.",
            "ProductionYear": 2020,
            "ImageTags": { "Primary": "abc" },
            "UserData": { "Played": false, "IsFavorite": false, "PlaybackPositionTicks": 0 }
        });
        let bare = json!({
            "Id": "m2", "Type": "Movie", "Name": "Harbour Film",
            "ProductionYear": 2020,
            "UserData": { "Played": false, "IsFavorite": false, "PlaybackPositionTicks": 0 }
        });
        if path.starts_with("/Users/u1/Items/m2") {
            return Response::json(&bare.to_string());
        }
        if path.starts_with("/Users/u1/Items/m1") {
            return Response::json(&movie.to_string());
        }
        if path == "/Items" {
            return Response::json(&json!({ "Items": [movie], "TotalRecordCount": 1 }).to_string());
        }
        Response::json(&json!({ "Items": [], "TotalRecordCount": 0 }).to_string())
    })
}

fn tmdb_server(hits: Arc<AtomicUsize>) -> common::FakeServer {
    serve(move |r| {
        hits.fetch_add(1, Ordering::SeqCst);
        if r.path.contains("/configuration") {
            return Response::json(r#"{"images":{"secure_base_url":"http://img.example/"}}"#);
        }
        if r.path.contains("/movie/1") {
            return Response::json(r#"{"id":1,"title":"Harbour Film","release_date":"2020-01-01","overview":"From TMDB.","poster_path":"/p.jpg"}"#);
        }
        Response::json(r#"{"results":[{"id":1,"title":"Harbour Film","release_date":"2020-01-01","overview":"From TMDB."}]}"#)
    })
}

fn setup(mode: Mode) -> (Arc<dyn Provider>, Enricher, Arc<AtomicUsize>, Vec<common::FakeServer>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let tmdb_fake = tmdb_server(hits.clone());
    let emby_fake = emby_server();
    let dir = std::env::temp_dir().join(format!(
        "tvb-jf-meta-{}-{}",
        std::process::id(),
        mode.key()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let config = tv_store::ConfigStore::open(&dir).unwrap();
    let library = tv_store::LibraryStore::open(&dir).unwrap();
    set_mode(&config, "emby", mode).unwrap();
    let base = tmdb_fake.base.clone();
    let services: tv_core::metadata::enricher::Services = Arc::new(move |_| {
        Some(Arc::new(Tmdb::with_base(
            &base,
            "key",
            "en-US",
            std::time::Duration::from_secs(2),
        )) as Arc<dyn tv_core::metadata::MetadataService>)
    });
    let enricher = Enricher::new(
        config,
        library,
        services,
        tv_core::metadata::enricher::system_clock(),
    );
    let e = Jellyfin::with_flavor(Flavor::Emby, "emby", "Emby", &emby_fake.base, "tvbench-test");
    e.login("user", "pw").unwrap();
    let wrapped = Enriched::wrap(Arc::new(e), enricher.clone());
    (wrapped, enricher, hits, vec![tmdb_fake, emby_fake])
}

fn details_of(p: &dyn Provider) -> tv_core::media::MediaItem {
    details_id(p, "m1")
}

fn details_id(p: &dyn Provider, id: &str) -> tv_core::media::MediaItem {
    pollster::block_on(
        p.details()
            .unwrap()
            .details(&Ctx::default(), &MediaId::new("emby", id)),
    )
    .unwrap()
    .item
}

fn listed(p: &dyn Provider) -> tv_core::media::MediaItem {
    pollster::block_on(p.browse().unwrap().section_items(
        &Ctx::default(),
        "movies",
        PageRequest::first(10),
    ))
    .map(|mut page| page.items.remove(0))
    .unwrap_or_else(|_| details_of(p))
}

#[test]
fn a_server_item_with_its_own_overview_and_poster_is_not_touched_or_queued_even_with_tmdb_on() {
    let (p, enricher, hits, _keep) = setup(Mode::Tmdb);
    let item = details_of(&*p);
    assert_eq!(item.overview.as_deref(), Some("The server's own plot."));
    assert!(item.metadata_from.is_none());
    assert!(item.artwork.iter().any(|i| i.kind == ImageKind::Poster && i.url.is_some()));
    let in_list = listed(&*p);
    assert_eq!(in_list.overview.as_deref(), Some("The server's own plot."));
    assert_eq!(hits.load(Ordering::SeqCst), 0, "TMDB was asked about a complete item");
    assert_eq!(enricher.library().queue_len(), 0, "a complete item was queued");
}

#[test]
fn the_same_source_switched_on_fills_only_an_item_the_server_left_bare() {
    let (p, _e, hits, _keep) = setup(Mode::Tmdb);
    let bare = details_id(&*p, "m2");
    assert_eq!(bare.overview.as_deref(), Some("From TMDB."));
    assert_eq!(bare.metadata_from.as_deref(), Some("TMDB"));
    assert!(hits.load(Ordering::SeqCst) > 0);
    let (q, _e, hits, _keep) = setup(Mode::Off);
    let bare = details_id(&*q, "m2");
    assert!(bare.overview.is_none());
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn with_the_setting_off_a_server_item_never_reaches_tmdb() {
    let (p, enricher, hits, _keep) = setup(Mode::Off);
    let _ = details_of(&*p);
    let _ = listed(&*p);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert_eq!(enricher.library().queue_len(), 0);
    let _ = Mutex::new(0);
}
