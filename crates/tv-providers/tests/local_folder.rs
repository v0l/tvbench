use std::fs;
use std::path::{Path, PathBuf};

use tv_core::media::{MediaId, MediaKind};
use tv_core::provider::*;
use tv_core::provider_tests::{Fixture, run_blocking};
use tv_providers::local_folder::LocalFolder;

fn touch(p: &Path, body: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
}

fn build_tree(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("tvb-lf-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    touch(
        &root.join("Evening Orchestra (2023)/Evening Orchestra (2023).mp4"),
        "x",
    );
    touch(
        &root.join("Evening Orchestra (2023)/Evening Orchestra (2023).json"),
        r#"{"overview":"A conductor returns home.","genres":["Drama"],"runtime_minutes":118,"cast":["Mara Ellison"]}"#,
    );
    touch(
        &root.join("Salt and Signal (2021)/Salt and Signal (2021).mkv"),
        "x",
    );
    touch(
        &root.join("Salt and Signal (2021)/Salt and Signal (2021).nfo"),
        "<movie><title>Salt and Signal</title><plot>A voice on the radio.</plot><genre>Thriller</genre><year>2021</year></movie>",
    );
    touch(
        &root.join("Paper Harbour (2017)/Paper Harbour (2017).mp4"),
        "x",
    );
    touch(
        &root.join("Lighthouse Row/Season 01/Lighthouse Row S01E01.mp4"),
        "x",
    );
    touch(
        &root.join("Lighthouse Row/Season 01/Lighthouse Row S01E02.mp4"),
        "x",
    );
    touch(
        &root.join("Lighthouse Row/Season 02/Lighthouse Row S02E01.mp4"),
        "x",
    );
    touch(
        &root.join("Cloud Cartographers/series.json"),
        r#"{"anime":true,"genres":["Fantasy"]}"#,
    );
    touch(
        &root.join("Cloud Cartographers/Season 01/Cloud Cartographers S01E01.mp4"),
        "x",
    );
    touch(
        &root.join("Cloud Cartographers/Season 01/Cloud Cartographers S01E02.mp4"),
        "x",
    );
    touch(
        &root.join("Cloud Cartographers/Season 02/Cloud Cartographers S02E01.mp4"),
        "x",
    );
    root
}

fn first_id(p: &LocalFolder, row: &str) -> MediaId {
    let page = pollster::block_on(tv_core::provider::Provider::browse(p).unwrap().row_items(
        &Ctx::default(),
        row,
        PageRequest::first(50),
    ))
    .unwrap();
    page.items[0].id.clone()
}

#[test]
fn local_folder_passes_the_conformance_suite() {
    let root = build_tree("conf");
    let p = LocalFolder::open("films", "Films", &root, root.join(".state.json"));
    let movie = first_id(&p, "movies");
    let fx = Fixture {
        search_query: "orchestra".into(),
        search_hit_title: "Evening Orchestra".into(),
        details: vec![(movie.clone(), MediaKind::Movie, false)],
        playable: movie.clone(),
        unplayable: None,
        missing: MediaId::new("films", "nope"),
        expect_kinds: vec![MediaKind::Movie, MediaKind::Show],
        live_channel: None,
    };
    run_blocking(&p, &fx);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn sidecars_and_numbering_are_read() {
    let root = build_tree("meta");
    let p = LocalFolder::open("films", "Films", &root, root.join(".state.json"));
    let ctx = Ctx::default();
    let browse = Provider::browse(&p).unwrap();
    let shows = pollster::block_on(browse.row_items(&ctx, "shows", PageRequest::first(50)))
        .unwrap()
        .items;
    let anime = shows
        .iter()
        .find(|s| s.kind == MediaKind::Anime)
        .expect("anime flag from series.json");
    assert_eq!(anime.title, "Cloud Cartographers");
    let d = pollster::block_on(Provider::details(&p).unwrap().details(&ctx, &anime.id)).unwrap();
    assert_eq!(d.children.len(), 2);
    let season2 = d
        .children
        .iter()
        .find(|c| c.season_number == Some(2))
        .unwrap();
    let eps =
        pollster::block_on(Provider::details(&p).unwrap().details(&ctx, &season2.id)).unwrap();
    assert_eq!(eps.children[0].absolute_number, Some(3));

    let movies = pollster::block_on(browse.row_items(&ctx, "movies", PageRequest::first(50)))
        .unwrap()
        .items;
    let eo = movies
        .iter()
        .find(|m| m.title == "Evening Orchestra")
        .unwrap();
    assert_eq!(eo.runtime_secs, Some(118 * 60));
    assert_eq!(eo.genres, vec!["Drama".to_string()]);
    let salt = movies
        .iter()
        .find(|m| m.title == "Salt and Signal")
        .unwrap();
    assert_eq!(salt.overview.as_deref(), Some("A voice on the radio."));
    assert_eq!(salt.year, Some(2021));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn progress_survives_a_restart() {
    let root = build_tree("state");
    let state = root.join(".state.json");
    let ctx = Ctx::default();
    let id = {
        let p = LocalFolder::open("films", "Films", &root, state.clone());
        let id = first_id(&p, "movies");
        pollster::block_on(Provider::progress(&p).unwrap().report(
            &ctx,
            &id,
            ProgressReport {
                position_secs: 321,
                finished: false,
            },
        ))
        .unwrap();
        id
    };
    let p2 = LocalFolder::open("films", "Films", &root, state);
    let d = pollster::block_on(Provider::details(&p2).unwrap().details(&ctx, &id)).unwrap();
    assert_eq!(d.item.resume_secs, Some(321));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn missing_folder_reports_offline() {
    let p = LocalFolder::open(
        "x",
        "X",
        Path::new("/nonexistent/tvbench"),
        PathBuf::from("/tmp/none.json"),
    );
    assert_eq!(
        pollster::block_on(Provider::health(&p, &Ctx::default())),
        Err(ProviderError::Offline)
    );
}
