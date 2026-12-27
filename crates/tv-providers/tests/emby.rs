#![cfg(feature = "emby")]

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use common::{Request, Response, serve};
use serde_json::{Value, json};
use tv_core::media::{MediaId, MediaKind};
use tv_core::provider::*;
use tv_core::provider_tests::{Fixture, run_blocking};
use tv_core::registry::{Config, MemoryCredentials, Registry};
use tv_providers::jellyfin::{Flavor, Jellyfin};

#[derive(Default, Clone)]
struct UserData {
    ticks: u64,
    played: bool,
    favourite: bool,
}

type State = Arc<Mutex<HashMap<String, UserData>>>;

const USER: &str = "u1";
const TOKEN: &str = "tok";

static PLAYBACK_BODIES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn catalogue() -> Vec<(
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
)> {
    vec![
        ("m1", "Movie", "Harbour Film", None),
        ("m2", "Movie", "Salt Documentary", None),
        ("s1", "Series", "Lighthouse Row", None),
        ("se1", "Season", "Season 1", Some("s1")),
        ("c1", "TvChannel", "Harbour Weather", None),
    ]
}

fn item_json(id: &str, state: &State) -> Option<Value> {
    let (id, kind, name, parent) = catalogue().into_iter().find(|c| c.0 == id)?;
    let ud = state.lock().unwrap().get(id).cloned().unwrap_or_default();
    Some(json!({
        "Id": id,
        "Type": kind,
        "Name": name,
        "SeriesId": parent,
        "IndexNumber": 1,
        "ChildCount": if kind == "Series" { 1 } else { 0 },
        "UserData": {
            "Played": ud.played,
            "IsFavorite": ud.favourite,
            "PlaybackPositionTicks": ud.ticks
        },
        "Chapters": [
            { "Name": "Start", "StartPositionTicks": 0, "ImageTag": "t0" },
            { "Name": "Middle", "StartPositionTicks": 600_000_000u64, "ImageTag": "t1" }
        ],
        "MediaSources": [{
            "Id": id,
            "Container": "mkv",
            "Bitrate": 5_000_000,
            "SupportsDirectPlay": true,
            "SupportsDirectStream": true,
            "MediaStreams": [
                { "Type": "Video", "Index": 0, "Codec": "h264", "Width": 1920, "Height": 1080 },
                { "Type": "Audio", "Index": 1, "Codec": "aac", "Language": "eng", "Channels": 2, "IsDefault": true, "DisplayTitle": "English" },
                { "Type": "Subtitle", "Index": 2, "Codec": "subrip", "Language": "eng", "IsForced": true, "IsHearingImpaired": true, "IsTextSubtitleStream": true },
                { "Type": "Subtitle", "Index": 3, "Codec": "PGSSUB", "Language": "eng", "IsTextSubtitleStream": false },
                { "Type": "Subtitle", "Index": 4, "Codec": "ass", "Language": "fre", "IsExternal": true, "IsTextSubtitleStream": true },
                { "Type": "Subtitle", "Index": 5, "Codec": "PGSSUB", "Language": "ger", "IsExternal": true, "IsTextSubtitleStream": false }
            ]
        }]
    }))
}

fn list(kinds: &[&str], state: &State, needle: Option<&str>) -> Value {
    let items: Vec<Value> = catalogue()
        .into_iter()
        .filter(|c| kinds.contains(&c.1))
        .filter(|c| needle.is_none_or(|n| c.2.to_lowercase().contains(n)))
        .filter_map(|c| item_json(c.0, state))
        .collect();
    json!({ "Items": items, "TotalRecordCount": items.len() })
}

fn query(path: &str, key: &str) -> Option<String> {
    let q = path.split_once('?')?.1;
    q.split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.replace("%20", " ").replace("%2C", ","))
}

fn rfc3339(from: chrono::DateTime<chrono::Utc>, offset_secs: i64) -> String {
    let t = from + chrono::Duration::seconds(offset_secs);
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn fake(state: State, seen: Arc<Mutex<Vec<String>>>) -> common::FakeServer {
    let started = chrono::Utc::now();
    serve(move |req: &Request| {
        seen.lock()
            .unwrap()
            .push(format!("{} {}", req.method, req.path));
        let path = req.path.split('?').next().unwrap();
        let Some(path) = path.strip_prefix("/emby") else {
            return Response::status(404);
        };
        if path == "/System/Info/Public" {
            return Response::json("{}");
        }
        let header = req
            .headers
            .iter()
            .find(|(k, _)| k == "x-emby-authorization")
            .map(|(_, v)| v.clone());
        if path == "/Users/AuthenticateByName" {
            return match header {
                Some(_) => Response::json(&format!(
                    "{{\"AccessToken\":\"{TOKEN}\",\"User\":{{\"Id\":\"{USER}\"}}}}"
                )),
                None => Response::status(401),
            };
        }
        if !header.is_some_and(|h| h.contains(&format!("Token=\"{TOKEN}\""))) {
            return Response::status(401);
        }
        let json = |v: Value| Response::json(&v.to_string());
        match (req.method.as_str(), path) {
            ("GET", p) if p == format!("/Users/{USER}/Views") => json(json!({ "Items": [
                { "Name": "Films", "CollectionType": "movies" },
                { "Name": "Series", "CollectionType": "tvshows" }
            ]})),
            ("GET", "/Items") => {
                let types = query(&req.path, "IncludeItemTypes").unwrap_or_default();
                let kinds: Vec<&str> = types.split(',').collect();
                let needle = query(&req.path, "searchTerm").map(|n| n.to_lowercase());
                let mut v = list(&kinds, &state, needle.as_deref());
                let all = v["Items"].as_array().unwrap().clone();
                let start: usize = query(&req.path, "StartIndex")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let limit: usize = query(&req.path, "Limit")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(all.len());
                v["Items"] = Value::Array(all.into_iter().skip(start).take(limit).collect());
                json(v)
            }
            ("GET", p) if p == format!("/Users/{USER}/Items/Resume") => {
                let mut v = list(&["Movie"], &state, None);
                let items: Vec<Value> = v["Items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|i| i["UserData"]["PlaybackPositionTicks"].as_u64().unwrap_or(0) > 0)
                    .cloned()
                    .collect();
                v["Items"] = Value::Array(items);
                json(v)
            }
            ("GET", "/Shows/NextUp") => json(json!({ "Items": [], "TotalRecordCount": 0 })),
            ("GET", "/Shows/s1/Seasons") => json(list(&["Season"], &state, None)),
            ("GET", "/LiveTv/Channels") => {
                let items: Vec<Value> = catalogue()
                    .into_iter()
                    .filter(|c| c.1 == "TvChannel")
                    .map(|(id, kind, name, parent)| {
                        json!({
                            "Id": id,
                            "Type": kind,
                            "Name": name,
                            "Number": "101",
                            "SeriesId": parent,
                        })
                    })
                    .collect();
                json(json!({ "Items": items, "TotalRecordCount": items.len() }))
            }
            ("GET", "/LiveTv/Programs") => {
                let wants = query(&req.path, "ChannelIds").unwrap_or_default();
                let items: Vec<Value> = (0..3)
                    .filter(|_| wants == "c1")
                    .map(|i| {
                        json!({
                            "Id": format!("p{i}"),
                            "ChannelId": "c1",
                            "Name": format!("Harbour Programme {i}"),
                            "StartDate": rfc3339(started, i as i64 * 1800 - 600),
                            "EndDate": rfc3339(started, (i + 1) as i64 * 1800 - 600),
                        })
                    })
                    .collect();
                json(json!({ "Items": items, "TotalRecordCount": items.len() }))
            }
            ("GET", p) if p.starts_with(&format!("/Users/{USER}/Items/")) => {
                let id = p.rsplit('/').next().unwrap();
                match item_json(id, &state) {
                    Some(v) => json(v),
                    None => Response::status(404),
                }
            }
            ("POST", p)
                if p.starts_with(&format!("/Users/{USER}/Items/")) && p.ends_with("/UserData") =>
            {
                let id = p.split('/').nth(4).unwrap().to_string();
                let body: Value = serde_json::from_str(&req.body).unwrap();
                let mut st = state.lock().unwrap();
                let e = st.entry(id).or_default();
                e.ticks = body["PlaybackPositionTicks"].as_u64().unwrap_or(0);
                e.played = body["Played"].as_bool().unwrap_or(false);
                Response::json("{}")
            }
            ("POST", p) if p.starts_with(&format!("/Users/{USER}/FavoriteItems/")) => {
                let id = p.rsplit('/').next().unwrap().to_string();
                state.lock().unwrap().entry(id).or_default().favourite = true;
                Response::json("{}")
            }
            ("POST", p) if p.starts_with("/Items/") && p.ends_with("/PlaybackInfo") => {
                let id = p.split('/').nth(2).unwrap();
                let mut v = item_json(id, &state).unwrap();
                let cap: u64 = query(&req.path, "MaxStreamingBitrate")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(u64::MAX);
                let src = &mut v["MediaSources"][0];
                PLAYBACK_BODIES.lock().unwrap().push(req.body.clone());
                let forced = query(&req.path, "EnableDirectPlay").as_deref() == Some("false");
                if forced {
                    src["SupportsDirectPlay"] = json!(false);
                    src["SupportsDirectStream"] = json!(false);
                    src["TranscodingUrl"] = json!(format!(
                        "/videos/{id}/master.m3u8?TranscodeReasons=VideoCodecNotSupported&ApiKey={TOKEN}"
                    ));
                }
                if cap < 5_000_000 {
                    src["SupportsDirectPlay"] = json!(false);
                    src["SupportsDirectStream"] = json!(false);
                    src["TranscodingUrl"] = json!(format!(
                        "/videos/{id}/master.m3u8?TranscodeReasons=ContainerBitrateExceedsLimit&ApiKey={TOKEN}"
                    ));
                }
                json(json!({ "MediaSources": [src.clone()], "PlaySessionId": "ps" }))
            }
            ("POST", "/Sessions/Playing")
            | ("POST", "/Sessions/Playing/Progress")
            | ("POST", "/Sessions/Playing/Stopped") => {
                let body: Value = serde_json::from_str(&req.body).unwrap();
                let id = body["ItemId"].as_str().unwrap().to_string();
                let mut st = state.lock().unwrap();
                st.entry(id).or_default().ticks = body["PositionTicks"].as_u64().unwrap_or(0);
                Response::status(204)
            }
            ("GET", "/Sessions") => json(json!([{
                "DeviceId": "tvbench-test",
                "NowPlayingItem": { "Id": "m1" },
                "PlayState": { "PlayMethod": "DirectPlay" }
            }])),
            _ => Response::status(404),
        }
    })
}

fn signed_in(server: &common::FakeServer) -> Jellyfin {
    let e = Jellyfin::with_flavor(Flavor::Emby, "emby", "Emby", &server.base, "tvbench-test");
    e.login("user", "pw").unwrap();
    e
}

#[test]
fn every_text_subtitle_has_an_srt_url_and_no_picture_subtitle_has_one() {
    let server = fake(State::default(), Arc::default());
    let p = signed_in(&server);
    let t = Provider::tracks(&p).unwrap();
    let id = MediaId::new("emby", "m1");
    let list = pollster::block_on(t.tracks(&Ctx::default(), &id)).unwrap();
    let urls: Vec<_> = list
        .subtitles
        .iter()
        .map(|s| {
            s.url
                .as_deref()
                .map(|u| u.split('?').next().unwrap().to_string())
        })
        .collect();
    let srt = |i: u32| {
        Some(format!(
            "{}/emby/Videos/m1/m1/Subtitles/{i}/0/Stream.srt",
            server.base
        ))
    };
    assert_eq!(urls, [srt(2), None, srt(4), None]);
}

#[test]
fn the_background_guide_worker_leaves_a_server_guide_alone() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let server = fake(State::default(), seen.clone());
    let p = signed_in(&server);
    let live = Provider::live(&p).unwrap();
    let ctx = Ctx::default();
    let before = pollster::block_on(live.guide(&ctx, &MediaId::new("emby", "c1"))).unwrap();
    assert_eq!(before.len(), 3);
    assert_eq!(
        pollster::block_on(live.background_guide_step(&ctx, &[])),
        Err(ProviderError::Unsupported)
    );
    assert_eq!(
        pollster::block_on(live.now_next_here(&ctx, &MediaId::new("emby", "c1"))),
        Err(ProviderError::Unsupported)
    );
    let after = pollster::block_on(live.guide(&ctx, &MediaId::new("emby", "c1"))).unwrap();
    assert_eq!(before, after);
    assert!(
        !seen.lock().unwrap().iter().any(|c| c.contains("background")),
        "no guide write path exists for a server guide"
    );
}

#[test]
fn emby_passes_the_conformance_suite() {
    let state = State::default();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let server = fake(state, seen.clone());
    let p = signed_in(&server);
    let fx = Fixture {
        search_query: "harbour".into(),
        search_hit_title: "Harbour Film".into(),
        details: vec![
            (MediaId::new("emby", "m1"), MediaKind::Movie, false),
            (MediaId::new("emby", "s1"), MediaKind::Show, true),
        ],
        playable: MediaId::new("emby", "m1"),
        unplayable: None,
        missing: MediaId::new("emby", "nope"),
        expect_kinds: vec![MediaKind::Movie, MediaKind::Show],
        live_channel: Some(MediaId::new("emby", "c1")),
    };
    run_blocking(&p, &fx);
    let calls = seen.lock().unwrap();
    assert!(
        calls
            .iter()
            .all(|c| c.split(' ').nth(1).unwrap().starts_with("/emby/"))
    );
}

#[test]
fn emby_stream_url_carries_the_emby_prefix_and_token() {
    let server = fake(State::default(), Arc::default());
    let p = signed_in(&server);
    let s = pollster::block_on(
        Provider::playable(&p)
            .unwrap()
            .streams(&Ctx::default(), &MediaId::new("emby", "m1")),
    )
    .unwrap();
    assert_eq!(
        s[0].url,
        format!(
            "{}/Videos/m1/stream?static=true&MediaSourceId=m1&api_key={TOKEN}",
            server.base.to_string() + "/emby"
        )
    );
    assert_eq!(Provider::icon(&p), "emby");
}

#[test]
fn registry_builds_emby_with_credentials_by_reference() {
    let server = fake(State::default(), Arc::default());
    let toml = format!(
        "[[provider]]\nid='den'\ntype='emby'\nname='Den'\nurl='{}/'\ncredentials='den'\n",
        server.base
    );
    assert!(Config::parse(&format!("{toml}token='x'\n")).is_err());
    let cfg = Config::parse(&toml).unwrap();
    let creds = MemoryCredentials::default();
    tv_core::registry::CredentialStore::set(&creds, "den", &format!("{USER}:{TOKEN}")).unwrap();
    let mut r = Registry::new();
    tv_providers::register_all(&mut r);
    assert!(r.build(&cfg, &creds).is_empty());
    let p = r.get("den").unwrap();
    assert_eq!(p.auth_state(), AuthState::SignedIn);
    let rows = pollster::block_on(p.browse().unwrap().sections(&Ctx::default())).unwrap();
    assert_eq!(rows.len(), 2);
}

#[test]
fn emby_without_a_url_fails_to_build() {
    let cfg = Config::parse("[[provider]]\nid='den'\ntype='emby'\n").unwrap();
    let mut r = Registry::new();
    tv_providers::register_all(&mut r);
    let failures = r.build(&cfg, &MemoryCredentials::default());
    assert_eq!(failures.len(), 1);
}

#[test]
fn wrong_token_is_unauthorised() {
    let server = fake(State::default(), Arc::default());
    let p = Jellyfin::with_flavor(Flavor::Emby, "emby", "Emby", &server.base, "x")
        .with_token("bad", USER);
    let r = pollster::block_on(Provider::browse(&p).unwrap().sections(&Ctx::default()));
    assert_eq!(r.unwrap_err(), ProviderError::Unauthorised);
}

fn with_allow(server: &common::FakeServer, allow: bool) -> Jellyfin {
    let mut map = std::collections::BTreeMap::new();
    map.insert("allow_transcode".to_string(), allow.to_string());
    signed_in(server).with_options(tv_providers::jellyfin::Options::from_map(&map))
}

#[test]
fn a_transcode_option_asks_for_the_hardware_profile_and_needs_the_setting() {
    use tv_core::playback::PlayMethod;
    let server = fake(State::default(), Arc::default());
    let id = MediaId::new("emby", "m1");
    let ctx = Ctx::default();

    let off = with_allow(&server, false);
    let q = Provider::quality(&off).unwrap();
    let refused = pollster::block_on(q.stream_with(&ctx, &id, "transcode:h264:1280x720", 0));
    assert!(refused.is_err());
    assert!(pollster::block_on(q.quality(&ctx, &id)).unwrap().can_transcode);

    PLAYBACK_BODIES.lock().unwrap().clear();
    let on = with_allow(&server, true);
    let q = Provider::quality(&on).unwrap();
    let (stream, info) =
        pollster::block_on(q.stream_with(&ctx, &id, "transcode:h264:1280x720", 0)).unwrap();
    assert_eq!(info.method, PlayMethod::Transcode);
    assert!(stream.url.contains("master.m3u8"));
    let body: Value = serde_json::from_str(PLAYBACK_BODIES.lock().unwrap().last().unwrap()).unwrap();
    let profile = &body["DeviceProfile"];
    assert_eq!(profile["TranscodingProfiles"][0]["VideoCodec"], "h264");
    let conditions = profile["CodecProfiles"][0]["Conditions"].to_string();
    assert!(conditions.contains("\"1280\"") && conditions.contains("\"720\""));
    assert!(conditions.contains("VideoBitDepth"));
}
