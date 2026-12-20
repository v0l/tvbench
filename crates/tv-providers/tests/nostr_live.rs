#![cfg(feature = "nostr-live")]

use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use nostr::prelude::*;
use tv_core::media::{MediaId, MediaKind};
use tv_core::provider::*;
use tv_core::provider_tests::{Fixture, run_blocking};
use tv_core::registry::{Config, MemoryCredentials, Registry};
use tv_providers::nostr_live::{
    NIP53_STALE_AFTER, NostrLive, Skip, coordinate_key, parse_relays, stream_of,
};

const RECORDED: &str = include_str!("fixtures/nostr_live.json");
const TEST_KEY: &str = "6b911fd37cdf5c81d4c0adb1ab7fa822ed253ab0ad9aa18d77257c88b29b718e";
const HLS: &str = "https://streams.example/live/index.m3u8";

fn recorded(name: &str) -> Event {
    let all: serde_json::Value = serde_json::from_str(RECORDED).unwrap();
    Event::from_json(all[name].to_string()).unwrap()
}

fn now() -> u64 {
    let all: serde_json::Value = serde_json::from_str(RECORDED).unwrap();
    all["captured_at"].as_u64().unwrap() + 60
}

fn signed(kind: Kind, content: &str, at: u64, tags: &[&[&str]]) -> Event {
    EventBuilder::new(kind, content)
        .tags(tags.iter().map(|t| Tag::parse(t.iter().copied()).unwrap()))
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(&Keys::parse(TEST_KEY).unwrap())
        .unwrap()
}

fn live(d: &str, title: &str, extra: &[&[&str]]) -> Event {
    let (id, name) = (["d", d], ["title", title]);
    let mut tags: Vec<&[&str]> = vec![&id, &name];
    tags.extend_from_slice(extra);
    signed(Kind::LiveEvent, "", now() - 30, &tags)
}

fn good(d: &str, title: &str) -> Event {
    live(d, title, &[&["status", "live"], &["streaming", HLS]])
}

fn forged() -> Event {
    let mut v: serde_json::Value = serde_json::from_str(&recorded("newer").as_json()).unwrap();
    v["tags"][3][1] = "Someone else's stream".into();
    Event::from_json(v.to_string()).unwrap()
}

struct Member {
    name: &'static str,
    event: Event,
    skip: Skip,
}

fn skipped_class() -> Vec<Member> {
    let stale = now() - NIP53_STALE_AFTER.as_secs() - 1;
    vec![
        Member {
            name: "a title changed after signing",
            event: forged(),
            skip: Skip::BadSignature,
        },
        Member {
            name: "ended",
            event: live(
                "ended",
                "Over",
                &[&["status", "ended"], &["streaming", HLS]],
            ),
            skip: Skip::NotLive,
        },
        Member {
            name: "planned",
            event: live(
                "planned",
                "Soon",
                &[&["status", "planned"], &["streaming", HLS]],
            ),
            skip: Skip::NotLive,
        },
        Member {
            name: "no status",
            event: live("nostatus", "Unknown", &[&["streaming", HLS]]),
            skip: Skip::NotLive,
        },
        Member {
            name: "live but not refreshed within the stale window",
            event: signed(
                Kind::LiveEvent,
                "",
                stale,
                &[&["d", "stale"], &["status", "live"], &["streaming", HLS]],
            ),
            skip: Skip::Stale,
        },
        Member {
            name: "no streaming address",
            event: live("noaddr", "Nowhere", &[&["status", "live"]]),
            skip: Skip::NoAddress,
        },
        Member {
            name: "a voice room address",
            event: live(
                "room",
                "Voice chat",
                &[
                    &["status", "live"],
                    &["streaming", "wss+livekit://127.0.0.1:7880"],
                ],
            ),
            skip: Skip::NotPlayable("wss+livekit".into()),
        },
        Member {
            name: "a moq address only",
            event: live(
                "moq",
                "Moq only",
                &[
                    &["status", "live"],
                    &["streaming", "moq://streams.example:1443/"],
                ],
            ),
            skip: Skip::NotPlayable("moq".into()),
        },
    ]
}

enum Relay {
    Answers(Vec<Event>),
    Silent,
}

struct FakeRelay {
    url: String,
    requests: Arc<AtomicUsize>,
}

fn relay(kind: Relay) -> FakeRelay {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = requests.clone();
    let kind = Arc::new(kind);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let kind = kind.clone();
            let seen = seen.clone();
            std::thread::spawn(move || {
                let Ok(mut ws) = tungstenite::accept(stream) else {
                    return;
                };
                while let Ok(msg) = ws.read() {
                    let tungstenite::Message::Text(text) = msg else {
                        continue;
                    };
                    let Ok(ClientMessage::Req {
                        subscription_id,
                        filters,
                    }) = ClientMessage::from_json(text.as_bytes())
                    else {
                        continue;
                    };
                    seen.fetch_add(1, Ordering::SeqCst);
                    let Relay::Answers(events) = kind.as_ref() else {
                        continue;
                    };
                    for e in events {
                        if filters
                            .iter()
                            .any(|f| f.match_event(e, MatchEventOptions::new()))
                        {
                            let m = RelayMessage::event(
                                subscription_id.clone().into_owned(),
                                e.clone(),
                            );
                            let _ = ws.send(tungstenite::Message::text(m.as_json()));
                        }
                    }
                    let eose = RelayMessage::eose(subscription_id.into_owned());
                    let _ = ws.send(tungstenite::Message::text(eose.as_json()));
                }
            });
        }
    });
    FakeRelay { url, requests }
}

fn refused() -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("ws://{}", l.local_addr().unwrap())
}

fn provider(relays: &[&str]) -> NostrLive {
    NostrLive::new(
        "nostr",
        "Nostr live",
        relays.iter().map(|r| r.to_string()).collect(),
        false,
    )
    .with_clock(Arc::new(now))
}

fn quick() -> Ctx {
    Ctx {
        timeout: Duration::from_millis(600),
        ..Ctx::default()
    }
}

fn listed(p: &NostrLive, ctx: &Ctx) -> ProviderResult<Vec<tv_core::media::MediaItem>> {
    pollster::block_on(
        Provider::browse(p)
            .unwrap()
            .row_items(ctx, "live", PageRequest::first(50)),
    )
    .map(|p| p.items)
}

#[test]
fn a_recorded_stream_is_listed_once_with_its_newest_state_host_name_and_hls_address() {
    let r = relay(Relay::Answers(vec![
        recorded("older"),
        recorded("newer"),
        recorded("profile"),
    ]));
    let p = provider(&[&r.url]);
    let items = listed(&p, &quick()).unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    let it = &items[0];
    assert_eq!(it.title, "Bench Radio");
    assert_eq!(it.subtitle.as_deref(), Some("Kieran. 13 watching"));
    assert_eq!(it.kind, MediaKind::Channel);
    assert!(it.is_live());
    assert_eq!(it.id.id, coordinate_key(&recorded("newer")).unwrap());
    assert!(it.id.id.starts_with("naddr1"));
    assert!(
        it.artwork[0]
            .url
            .as_deref()
            .unwrap()
            .ends_with("thumb.webp?n=1797769598")
    );
    let streams =
        pollster::block_on(Provider::playable(&p).unwrap().streams(&quick(), &it.id)).unwrap();
    assert_eq!(
        streams[0].url,
        "https://api-uk.zap.stream/e44023c1-ec4d-4da7-a895-6b0a8dbca0d9/hls/live.m3u8"
    );
    assert!(streams[0].live);
}

#[test]
fn every_kind_of_event_that_cannot_be_watched_is_left_out_with_its_reason() {
    let class = skipped_class();
    for m in &class {
        assert_eq!(
            stream_of(&m.event, now()),
            Err(m.skip.clone()),
            "{}",
            m.name
        );
    }
    let mut events: Vec<Event> = class.into_iter().map(|m| m.event).collect();
    events.push(good("ok", "Still on"));
    let r = relay(Relay::Answers(events));
    let titles: Vec<String> = listed(&provider(&[&r.url]), &quick())
        .unwrap()
        .into_iter()
        .map(|i| i.title)
        .collect();
    assert_eq!(titles, vec!["Still on"]);
}

#[test]
fn a_refused_relay_and_a_silent_relay_do_not_hide_the_streams_of_a_working_one() {
    let works = relay(Relay::Answers(vec![good("a", "Alpha")]));
    let silent = relay(Relay::Silent);
    let p = provider(&[&refused(), &silent.url, &works.url]);
    let ctx = quick();
    assert_eq!(listed(&p, &ctx).unwrap()[0].title, "Alpha");
    assert_eq!(
        pollster::block_on(p.health(&ctx)).unwrap(),
        Health::Degraded
    );
    assert_eq!(silent.requests.load(Ordering::SeqCst), 2);
}

#[test]
fn with_no_relay_answering_the_source_is_offline_and_tries_again_next_time() {
    let p = provider(&[&refused()]);
    let ctx = quick();
    assert!(matches!(listed(&p, &ctx), Err(ProviderError::Offline)));
    assert_eq!(pollster::block_on(p.health(&ctx)).unwrap(), Health::Down);
}

#[test]
fn a_second_listing_inside_the_refresh_window_does_not_ask_the_relays_again() {
    let r = relay(Relay::Answers(vec![good("a", "Alpha"), good("b", "Beta")]));
    let p = provider(&[&r.url]);
    let ctx = quick();
    assert_eq!(listed(&p, &ctx).unwrap().len(), 2);
    let asked = r.requests.load(Ordering::SeqCst);
    assert_eq!(asked, 2, "one live events request and one profiles request");
    assert_eq!(listed(&p, &ctx).unwrap().len(), 2);
    let first = listed(&p, &ctx).unwrap().remove(0).id;
    pollster::block_on(Provider::details(&p).unwrap().details(&ctx, &first)).unwrap();
    assert_eq!(r.requests.load(Ordering::SeqCst), asked);
}

#[test]
fn streams_are_ordered_by_viewers_and_found_by_title_host_and_tag() {
    let r = relay(Relay::Answers(vec![
        live(
            "quiet",
            "Quiet room",
            &[
                &["status", "live"],
                &["streaming", HLS],
                &["current_participants", "2"],
            ],
        ),
        live(
            "busy",
            "Busy room",
            &[
                &["status", "live"],
                &["streaming", HLS],
                &["current_participants", "40"],
                &["t", "chess"],
            ],
        ),
        signed(
            Kind::Metadata,
            r#"{"name":"tester","display_name":"Test Host"}"#,
            now() - 100,
            &[],
        ),
    ]));
    let p = provider(&[&r.url]);
    let ctx = quick();
    let titles: Vec<String> = listed(&p, &ctx)
        .unwrap()
        .into_iter()
        .map(|i| i.title)
        .collect();
    assert_eq!(titles, vec!["Busy room", "Quiet room"]);
    let find = |q: &str| -> Vec<String> {
        pollster::block_on(
            Provider::search(&p)
                .unwrap()
                .search(&ctx, q, PageRequest::first(20)),
        )
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.title)
        .collect()
    };
    assert_eq!(find("quiet"), vec!["Quiet room"]);
    assert_eq!(find("CHESS"), vec!["Busy room"]);
    assert_eq!(find("test host").len(), 2);
    assert!(find("nothing like this").is_empty());
}

#[test]
fn the_source_passes_the_conformance_suite() {
    let r = relay(Relay::Answers(vec![good("a", "Alpha"), good("b", "Beta")]));
    let p = provider(&[&r.url]);
    let one = listed(&p, &quick()).unwrap().remove(0).id;
    let fx = Fixture {
        search_query: "beta".into(),
        search_hit_title: "Beta".into(),
        details: vec![(one.clone(), MediaKind::Channel, false)],
        playable: one,
        unplayable: None,
        missing: MediaId::new("nostr", "nope"),
        expect_kinds: vec![MediaKind::Channel],
        live_channel: None,
    };
    run_blocking(&p, &fx);
}

#[test]
fn a_stream_with_a_content_warning_shows_only_when_the_source_option_is_on() {
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let on_air = |d: &str, title: &str, extra: &[&[&str]]| {
        let (id, name) = (["d", d], ["title", title]);
        let mut tags: Vec<&[&str]> =
            vec![&id, &name, &["status", "live"], &["streaming", HLS]];
        tags.extend_from_slice(extra);
        signed(Kind::LiveEvent, "", wall, &tags)
    };
    let r = relay(Relay::Answers(vec![
        on_air("plain", "Plain", &[]),
        on_air("warned", "Warned", &[&["content-warning", "nsfw"]]),
    ]));
    let titles = |option: &str| -> Vec<String> {
        let mut reg = Registry::new();
        tv_providers::register_all(&mut reg);
        let cfg = Config::parse(&format!(
            "[[provider]]\nid='nostr'\ntype='nostr_live'\n[provider.options]\nrelays='{}'\n{option}",
            r.url
        ))
        .unwrap();
        let errors = reg.build(&cfg, &MemoryCredentials::default());
        assert!(errors.is_empty(), "{errors:?}");
        let p = reg.get("nostr").unwrap();
        let mut v: Vec<String> = pollster::block_on(p.browse().unwrap().row_items(
            &quick(),
            "live",
            PageRequest::first(20),
        ))
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.title)
        .collect();
        v.sort();
        v
    };
    assert_eq!(titles(""), vec!["Plain"]);
    assert_eq!(titles("show_sensitive='true'\n"), vec!["Plain", "Warned"]);
}

#[test]
fn relay_lists_take_spaces_commas_and_lines_and_drop_what_is_not_a_relay() {
    assert_eq!(
        parse_relays(
            "wss://a.example, wss://b.example\nhttps://not-a-relay wss://a.example ws://c"
        ),
        vec!["wss://a.example", "wss://b.example", "ws://c"]
    );
    assert_eq!(
        parse_relays(tv_providers::specs::NOSTR_DEFAULT_RELAYS).len(),
        tv_providers::specs::NOSTR_DEFAULT_RELAYS.split(' ').count()
    );
}
