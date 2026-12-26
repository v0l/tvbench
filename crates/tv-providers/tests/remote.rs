#![cfg(unix)]

use std::time::Duration;

use tv_core::media::{MediaId, MediaKind};
use tv_core::provider::{Capability, Ctx, PageRequest, Provider, ProviderError};
use tv_core::provider_tests::{Fixture, run_blocking};
use tv_providers::remote::RemoteProvider;

const BIN: &str = env!("CARGO_BIN_EXE_tvbench-demo-provider");

fn config(id: &str) -> serde_json::Value {
    serde_json::json!({ "id": id })
}

fn fixture(p: &str) -> Fixture {
    Fixture {
        search_query: "orchestra".into(),
        search_hit_title: "Evening Orchestra".into(),
        details: vec![
            (MediaId::new(p, "movie-1"), MediaKind::Movie, false),
            (MediaId::new(p, "show-1"), MediaKind::Show, true),
            (MediaId::new(p, "anime-1"), MediaKind::Anime, true),
            (MediaId::new(p, "album-1"), MediaKind::Album, true),
        ],
        playable: MediaId::new(p, "movie-2"),
        unplayable: Some(MediaId::new(p, "show-1")),
        missing: MediaId::new(p, "nope"),
        expect_kinds: vec![
            MediaKind::Movie,
            MediaKind::Show,
            MediaKind::Anime,
            MediaKind::Album,
        ],
        live_channel: Some(MediaId::new(p, "channel-1")),
    }
}

#[test]
fn a_provider_process_over_a_unix_socket_passes_the_conformance_suite() {
    let p = RemoteProvider::spawn("rdemo", BIN, &[], &config("rdemo")).unwrap();
    assert_eq!(p.id(), "rdemo");
    assert_eq!(p.display_name(), "Remote demo");
    assert!(p.capabilities().contains(&Capability::Browse));
    run_blocking(&p, &fixture("rdemo"));
}

#[test]
fn two_provider_processes_run_side_by_side() {
    let a = RemoteProvider::spawn("ra", BIN, &[], &config("ra")).unwrap();
    let b = RemoteProvider::spawn("rb", BIN, &[], &config("rb")).unwrap();
    run_blocking(&a, &fixture("ra"));
    run_blocking(&b, &fixture("rb"));
}

#[test]
fn bare_ids_from_a_provider_get_the_launcher_namespace() {
    let p = RemoteProvider::spawn("ns", BIN, &[], &config("remote-side-name")).unwrap();
    let page = pollster::block_on(p.browse().unwrap().section_items(
        &Ctx::default(),
        "movies",
        PageRequest::first(5),
    ))
    .unwrap();
    assert!(!page.items.is_empty());
    for it in page.items {
        assert_eq!(it.id.provider, "ns");
    }
}

#[test]
fn the_registry_builds_remote_providers_from_toml_and_merges_their_rows() {
    let mut r = tv_core::registry::Registry::new();
    tv_providers::register_all(&mut r);
    let toml = format!(
        "[[provider]]\nid='one'\ntype='remote'\nname='Remote one'\npath='{BIN}'\n\n[[provider]]\nid='two'\ntype='remote'\nname='Remote two'\npath='{BIN}'\n"
    );
    let cfg = tv_core::registry::Config::parse(&toml).unwrap();
    let failures = r.build(&cfg, &tv_core::registry::MemoryCredentials::default());
    assert!(failures.is_empty(), "{failures:?}");
    let ctx = Ctx::default();
    let rows = pollster::block_on(r.merged_rows(&ctx));
    let cont = rows
        .iter()
        .find(|m| m.sources.len() == 2)
        .expect("a row merged from both processes");
    let items = pollster::block_on(r.row_items(&ctx, cont, 20)).unwrap();
    let badges: Vec<_> = items.iter().map(|b| b.badge.clone()).collect();
    assert!(badges.contains(&"Remote one".to_string()));
    assert!(badges.contains(&"Remote two".to_string()));
}

#[test]
fn a_remote_entry_without_a_path_fails_to_build_with_a_reason() {
    let mut r = tv_core::registry::Registry::new();
    tv_providers::register_all(&mut r);
    let cfg = tv_core::registry::Config::parse("[[provider]]\nid='x'\ntype='remote'\n").unwrap();
    let failures = r.build(&cfg, &tv_core::registry::MemoryCredentials::default());
    assert_eq!(failures.len(), 1);
    assert!(failures[0].1.to_string().contains("path"));
}

#[test]
fn a_missing_program_is_a_clear_error() {
    let err = RemoteProvider::spawn("x", "/nonexistent/tvbench-provider", &[], &config("x"))
        .err()
        .unwrap();
    assert!(err.to_string().contains("not found"), "{err}");
}

const SLOW_REQUEST_MS: u64 = 3_600_000;

#[test]
fn cancelling_a_slow_request_returns_cancelled_quickly() {
    let p = RemoteProvider::spawn_with_env(
        "slow",
        BIN,
        &[],
        &config("slow"),
        &[("TVBENCH_TEST_SLOW_MS", &SLOW_REQUEST_MS.to_string())],
    )
    .unwrap();
    let ctx = Ctx::default();
    let cancel = ctx.cancel.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        cancel.cancel();
    });
    let err = pollster::block_on(p.browse().unwrap().home_rows(&ctx)).unwrap_err();
    t.join().unwrap();
    assert_eq!(err, ProviderError::Cancelled);
}

#[test]
fn a_provider_starts_even_when_the_socket_path_would_exceed_sun_len() {
    let id = "a-very-long-provider-identifier-for-the-socket-path-check-1234567890";
    let p = RemoteProvider::spawn(id, BIN, &[], &config("long")).unwrap();
    assert!(pollster::block_on(p.health(&Ctx::default())).is_ok());
}

#[test]
fn a_provider_that_dies_is_reported_offline_not_a_hang() {
    let p = RemoteProvider::spawn("dies", BIN, &[], &config("dies")).unwrap();
    assert!(pollster::block_on(p.health(&Ctx::default())).is_ok());
    p.kill_for_test();
    let err = pollster::block_on(p.health(&Ctx::default())).unwrap_err();
    assert_eq!(err, ProviderError::Offline);
}
