use tv_core::media::{MediaId, MediaKind};
use tv_core::provider::*;
use tv_core::provider_tests::{Fixture, run_blocking};
use tv_providers::jellyfin::Jellyfin;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn server(device: &str) -> Option<Jellyfin> {
    let url = env("TVBENCH_JELLYFIN_URL")?;
    let user = env("TVBENCH_JELLYFIN_USER")?;
    let pw = env("TVBENCH_JELLYFIN_PASSWORD")?;
    let j = Jellyfin::new("jf", "Jellyfin test", &url, device);
    j.login(&user, &pw).expect("login against the test server");
    Some(j)
}

fn find(j: &Jellyfin, row: &str, title: &str) -> MediaId {
    let page = pollster::block_on(Provider::browse(j).unwrap().row_items(
        &Ctx::default(),
        row,
        PageRequest::first(50),
    ))
    .unwrap();
    page.items
        .into_iter()
        .find(|i| i.title == title)
        .unwrap_or_else(|| panic!("{title} not in {row}"))
        .id
}

#[test]
fn jellyfin_passes_the_conformance_suite() {
    let Some(j) = server("tvbench-test-conformance") else {
        eprintln!("skipped: set TVBENCH_JELLYFIN_URL, _USER and _PASSWORD");
        return;
    };
    let movie = find(&j, "movies", "Test Pattern (2020)");
    let show = find(&j, "shows", "Color Bars");
    let fx = Fixture {
        search_query: "test pattern".into(),
        search_hit_title: "Test Pattern (2020)".into(),
        details: vec![
            (movie.clone(), MediaKind::Movie, false),
            (show, MediaKind::Show, true),
        ],
        playable: movie,
        unplayable: None,
        missing: MediaId::new("jf", "00000000000000000000000000000000"),
        expect_kinds: vec![MediaKind::Movie, MediaKind::Show],
        live_channel: None,
    };
    run_blocking(&j, &fx);
}

#[test]
fn jellyfin_episodes_resume_and_stream_url_work() {
    let Some(j) = server("tvbench-test-episodes") else {
        return;
    };
    let ctx = Ctx::default();
    let show = find(&j, "shows", "Color Bars");
    let seasons = pollster::block_on(Provider::details(&j).unwrap().details(&ctx, &show)).unwrap();
    assert_eq!(seasons.children.len(), 1);
    assert_eq!(seasons.children[0].kind, MediaKind::Season);
    let eps = pollster::block_on(
        Provider::details(&j)
            .unwrap()
            .details(&ctx, &seasons.children[0].id),
    )
    .unwrap();
    assert_eq!(eps.children.len(), 2);
    assert_eq!(eps.children[0].kind, MediaKind::Episode);
    assert_eq!(eps.children[0].episode_number, Some(1));

    let ep = eps.children[1].id.clone();
    pollster::block_on(Provider::progress(&j).unwrap().report(
        &ctx,
        &ep,
        ProgressReport {
            position_secs: 3,
            finished: false,
        },
    ))
    .unwrap();
    let cont = pollster::block_on(Provider::browse(&j).unwrap().row_items(
        &ctx,
        "continue",
        PageRequest::first(10),
    ))
    .unwrap();
    let it = cont
        .items
        .iter()
        .find(|i| i.id == ep)
        .expect("episode is in continue watching");
    assert_eq!(it.resume_secs, Some(3));

    let streams = pollster::block_on(Provider::playable(&j).unwrap().streams(&ctx, &ep)).unwrap();
    assert!(streams[0].url.contains("/Videos/"));
    assert_eq!(streams[0].resume_secs, 3);
    assert!(!streams[0].audio.is_empty());
}

#[test]
fn wrong_password_is_unauthorised_and_dead_server_is_offline() {
    let Some(url) = env("TVBENCH_JELLYFIN_URL") else {
        return;
    };
    let j = Jellyfin::new("jf", "x", &url, "tvbench-test");
    assert_eq!(
        j.login("tester", "wrong").unwrap_err(),
        ProviderError::Unauthorised
    );
    let dead = Jellyfin::new("jf", "x", "http://127.0.0.1:1", "tvbench-test");
    assert_eq!(dead.login("a", "b").unwrap_err(), ProviderError::Refused);
    assert_eq!(
        pollster::block_on(Provider::health(&dead, &Ctx::default())),
        Err(ProviderError::Refused)
    );
}
