mod common;

use tv_core::media::MediaId;
use tv_core::playback::*;
use tv_core::provider::*;
use tv_providers::jellyfin::Jellyfin;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

type Asked = std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>;

fn uhd_server(offers_transcode: bool) -> (common::FakeServer, Jellyfin, Asked) {
    let asked = Asked::default();
    let seen = asked.clone();
    let server = common::serve(move |req| {
        let path = req.path.split('?').next().unwrap_or_default();
        let source = serde_json::json!({
            "Id": "uhd",
            "Container": "mkv",
            "Bitrate": 79_000_000u64,
            "SupportsDirectPlay": true,
            "MediaStreams": [
                { "Type": "Video", "Index": 0, "Codec": "hevc", "Width": 3840, "Height": 2160 },
                { "Type": "Audio", "Index": 1, "Codec": "truehd", "Channels": 8, "IsDefault": true },
                { "Type": "Audio", "Index": 3, "Codec": "ac3", "Channels": 6 }
            ]
        });
        if path == "/Users/AuthenticateByName" {
            return common::Response::json(r#"{"AccessToken":"tok","User":{"Id":"u1"}}"#);
        }
        if path == "/Items/uhd/PlaybackInfo" {
            seen.lock()
                .unwrap()
                .push((req.path.clone(), req.body.clone()));
            let mut source = source;
            let forced = req.path.contains("EnableDirectPlay=false");
            if forced && offers_transcode {
                source["SupportsDirectPlay"] = false.into();
                source["TranscodingUrl"] = "/videos/uhd/master.m3u8?ApiKey=tok".into();
            }
            let mut answer = serde_json::json!({ "MediaSources": [source] });
            if forced && !offers_transcode {
                answer["ErrorCode"] = "NoCompatibleStream".into();
            }
            return common::Response::json(&answer.to_string());
        }
        if path == "/Users/u1/Items/uhd" {
            let item = serde_json::json!({
                "Id": "uhd", "Type": "Movie", "Name": "Film", "MediaSources": [source]
            });
            return common::Response::json(&item.to_string());
        }
        common::Response::status(404)
    });
    let j = Jellyfin::new("jf", "Jellyfin test", &server.base, "tvbench-test");
    j.login("user", "pw").unwrap();
    (server, j, asked)
}

#[test]
fn every_quality_step_below_the_source_picture_opens_a_transcode() {
    let (_server, j, asked) = uhd_server(true);
    let q = Provider::quality(&j).unwrap();
    let id = MediaId::new("jf", "uhd");
    let ctx = Ctx::default();
    let options = pollster::block_on(q.quality(&ctx, &id)).unwrap().options;
    let steps: Vec<_> = options.iter().filter(|o| !o.direct).collect();
    assert!(!steps.is_empty());
    for step in steps {
        let (stream, info) = pollster::block_on(q.stream_with(&ctx, &id, &step.id, 0)).unwrap();
        assert_eq!(info.method, PlayMethod::Transcode, "{}", step.label);
        assert!(stream.url.contains("master.m3u8"), "{}", step.label);
        assert_eq!(info.bitrate, step.max_bitrate, "{}", step.label);
        assert_eq!(info.height, step.height, "{}", step.label);
        assert_eq!(info.video_codec.as_deref(), Some("h264"), "{}", step.label);
        let (_, body) = asked.lock().unwrap().last().cloned().unwrap();
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        let conditions = body["DeviceProfile"]["CodecProfiles"][0]["Conditions"].to_string();
        let height = format!("\"Value\":\"{}\"", step.height.unwrap());
        assert!(conditions.contains(&height), "{}: {conditions}", step.label);
    }
}

#[test]
fn a_quality_step_the_server_will_not_transcode_says_why() {
    let (_server, j, _) = uhd_server(false);
    let q = Provider::quality(&j).unwrap();
    let id = MediaId::new("jf", "uhd");
    let err = pollster::block_on(q.stream_with(&Ctx::default(), &id, "120", 0))
        .unwrap_err()
        .to_string();
    assert!(err.contains("NoCompatibleStream"), "{err}");
}

#[test]
fn changing_only_the_audio_track_asks_the_server_to_copy_it() {
    let (_server, j, _) = uhd_server(true);
    let q = Provider::quality(&j).unwrap();
    let id = MediaId::new("jf", "uhd");
    let (stream, info) =
        pollster::block_on(q.stream_with(&Ctx::default(), &id, "direct", 0)).unwrap();
    assert!(
        stream.url.contains("AudioStreamIndex=3&AudioCodec=ac3"),
        "{}",
        stream.url.replace("tok", "***")
    );
    assert_eq!(info.audio_codec.as_deref(), Some("ac3"));
}

fn server(device: &str) -> Option<(Jellyfin, String)> {
    let url = env("TVBENCH_JELLYFIN_URL")?;
    let user = env("TVBENCH_JELLYFIN_USER")?;
    let pw = env("TVBENCH_JELLYFIN_PASSWORD")?;
    let j = Jellyfin::new("jf", "Jellyfin test", &url, device);
    j.login(&user, &pw).expect("login against the test server");
    Some((j, url))
}

fn movie(j: &Jellyfin) -> MediaId {
    let page = pollster::block_on(Provider::browse(j).unwrap().row_items(
        &Ctx::default(),
        "movies",
        PageRequest::first(50),
    ))
    .unwrap();
    page.items
        .into_iter()
        .find(|i| i.title == "Test Pattern (2020)")
        .expect("test movie")
        .id
}

fn get_bytes(url: &str) -> (u16, Vec<u8>, String) {
    use std::io::Read;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let mut resp = agent.get(url).call().unwrap();
    let status = resp.status().as_u16();
    let ctype = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut buf = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(2_000_000)
        .read_to_end(&mut buf)
        .unwrap();
    (status, buf, ctype)
}

fn server_get(url: &str, user: &str, pw: &str, path: &str) -> serde_json::Value {
    let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
    let auth =
        "MediaBrowser Client=\"tvbench-test\", Device=\"t\", DeviceId=\"readback\", Version=\"1\"";
    let mut resp = agent
        .post(&format!("{url}/Users/AuthenticateByName"))
        .header("Authorization", auth)
        .send_json(serde_json::json!({ "Username": user, "Pw": pw }))
        .unwrap();
    let v: serde_json::Value = resp.body_mut().read_json().unwrap();
    let token = v["AccessToken"].as_str().unwrap().to_string();
    let mut r = agent
        .get(&format!("{url}{path}"))
        .header("Authorization", &format!("{auth}, Token=\"{token}\""))
        .call()
        .unwrap();
    r.body_mut().read_json().unwrap()
}

#[test]
fn tracks_list_embedded_and_external_with_flags() {
    let Some((j, _)) = server("tvbench-test-tracks") else {
        return;
    };
    let id = movie(&j);
    let t = Provider::tracks(&j).unwrap();
    let list = pollster::block_on(t.tracks(&Ctx::default(), &id)).unwrap();
    assert_eq!(list.audio.len(), 2);
    let eng = list
        .audio
        .iter()
        .find(|a| a.language.as_deref() == Some("eng"))
        .unwrap();
    assert!(eng.default);
    assert_eq!(eng.channels, Some(2));
    assert_eq!(eng.codec.as_deref(), Some("aac"));
    assert!(
        list.audio
            .iter()
            .any(|a| a.language.as_deref() == Some("jpn") && !a.default)
    );
    assert_eq!(list.subtitles.len(), 2);
    let ext = list
        .subtitles
        .iter()
        .find(|s| s.external)
        .expect("external subtitle");
    assert_eq!(ext.language.as_deref(), Some("fra"));
    assert!(ext.text_based);
    let url = ext.url.clone().expect("external subtitle has a url");
    let (status, body, _) = get_bytes(&url);
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&body).contains("External french"));
    let emb = list
        .subtitles
        .iter()
        .find(|s| !s.external)
        .expect("embedded subtitle");
    assert_eq!(emb.language.as_deref(), Some("eng"));
    let (status, body, _) = get_bytes(emb.url.as_deref().expect("text subtitle has a url"));
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&body).contains("-->"));
}

#[test]
fn chapters_have_names_starts_and_working_images() {
    let Some((j, _)) = server("tvbench-test-chapters") else {
        return;
    };
    let id = movie(&j);
    let c = Provider::chapters(&j).unwrap();
    let list = pollster::block_on(c.chapters(&Ctx::default(), &id)).unwrap();
    let names: Vec<_> = list.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(names, ["Intro", "Main", "Credits"]);
    let starts: Vec<_> = list.iter().map(|c| c.start_secs).collect();
    assert_eq!(starts, [0, 20, 250]);
    let url = list[1].image_url.clone().expect("chapter image url");
    let (status, body, ctype) = get_bytes(&url);
    assert_eq!(status, 200);
    assert_eq!(ctype, "image/jpeg");
    assert!(body.len() > 200 && body.starts_with(&[0xff, 0xd8]));
}

#[test]
fn quality_lists_profiles_and_a_low_cap_gives_an_hls_transcode_with_a_reason() {
    let Some((j, _)) = server("tvbench-test-quality") else {
        return;
    };
    let id = movie(&j);
    let q = Provider::quality(&j).unwrap();
    let ctx = Ctx::default();
    let opts = pollster::block_on(q.quality(&ctx, &id)).unwrap();
    let ids: Vec<_> = opts.options.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["direct", "120", "60", "20", "8", "4"]);
    assert_eq!(opts.selected, "direct");
    assert_eq!(opts.current.height, Some(720));
    assert_eq!(opts.current.video_codec.as_deref(), Some("h264"));
    assert_eq!(opts.current.container.as_deref(), Some("mkv"));
    assert_eq!(opts.current.method, PlayMethod::DirectPlay);

    let (direct, info) = pollster::block_on(q.stream_with(&ctx, &id, "direct", 7)).unwrap();
    assert_eq!(info.method, PlayMethod::DirectPlay);
    assert_eq!(direct.resume_secs, 7);
    assert!(direct.url.contains("/stream?static=true"));
    assert_eq!(get_bytes(&direct.url).0, 200);

    let (low, info) = pollster::block_on(q.stream_with(&ctx, &id, "4", 7)).unwrap();
    assert_eq!(info.method, PlayMethod::Transcode);
    assert!(
        info.reason
            .as_deref()
            .is_some_and(|r| r.contains("Bitrate")),
        "reason was {:?}",
        info.reason
    );
    assert_eq!(info.bitrate, Some(4_000_000));
    assert!(low.url.contains("/master.m3u8"), "{}", low.url);
    assert_eq!(low.resume_secs, 7);
    let (status, body, _) = get_bytes(&low.url);
    assert_eq!(status, 200);
    let text = String::from_utf8_lossy(&body);
    assert!(text.starts_with("#EXTM3U"), "{text}");

    assert!(pollster::block_on(q.stream_with(&ctx, &id, "bogus", 0)).is_err());
}

#[test]
fn trickplay_describes_tiles_and_the_sheet_downloads() {
    let Some((j, _)) = server("tvbench-test-trickplay") else {
        return;
    };
    let id = movie(&j);
    let t = Provider::trickplay(&j).unwrap();
    let tp = pollster::block_on(t.trickplay(&Ctx::default(), &id))
        .unwrap()
        .expect("trickplay is generated for the test movie");
    assert_eq!(tp.interval_ms, 10_000);
    assert_eq!((tp.tile_columns, tp.tile_rows), (10, 10));
    assert_eq!((tp.thumb_width, tp.thumb_height), (320, 180));
    assert!(tp.thumbnail_count >= 3);
    assert_eq!(tp.sheet_urls.len(), 1);
    let (status, body, ctype) = get_bytes(&tp.sheet_urls[0]);
    assert_eq!(status, 200);
    assert_eq!(ctype, "image/jpeg");
    assert!(body.starts_with(&[0xff, 0xd8]));
    let slot = tp.slot_at(25.0).unwrap();
    assert_eq!((slot.sheet, slot.column, slot.row), (0, 2, 0));
}

#[test]
fn segments_request_returns_intro_and_credits_from_the_chapter_provider_on_the_live_server() {
    let Some((j, _)) = server("tvbench-test-segments") else {
        return;
    };
    let id = movie(&j);
    let s = Provider::segments(&j).unwrap();
    let list = pollster::block_on(s.segments(&Ctx::default(), &id)).unwrap();
    let kinds: Vec<_> = list.iter().map(|x| x.kind).collect();
    assert_eq!(
        kinds,
        [SegmentKind::Intro, SegmentKind::Credits],
        "{list:?}"
    );
    assert!(list[0].start_secs.abs() < 0.1 && (list[0].end_secs - 20.0).abs() < 0.1);
    assert!((list[1].start_secs - 250.0).abs() < 0.1, "{list:?}");
    assert!((list[1].end_secs - 300.0).abs() < 0.1, "{list:?}");
}

#[test]
fn segments_map_jellyfin_json_into_seconds_and_kinds() {
    use common::{Request, Response, serve};
    let id = "108007db95e5d5b0b862f122427c81de";
    let server = serve(move |req: &Request| {
        let path = req.path.split('?').next().unwrap();
        match path {
            "/Users/AuthenticateByName" => {
                Response::json("{\"AccessToken\":\"tok\",\"User\":{\"Id\":\"u1\"}}")
            }
            p if p == format!("/Users/u1/Items/{id}") => Response::json(&format!(
                "{{\"Id\":\"{id}\",\"Type\":\"Movie\",\"Name\":\"M\"}}"
            )),
            "/MediaSegments/108007db-95e5-d5b0-b862-f122427c81de" => Response::json(
                "{\"Items\":[\
                {\"Type\":\"Outro\",\"StartTicks\":200000000,\"EndTicks\":300000000},\
                {\"Type\":\"Intro\",\"StartTicks\":30000000,\"EndTicks\":100000000},\
                {\"Type\":\"Recap\",\"StartTicks\":0,\"EndTicks\":20000000},\
                {\"Type\":\"Commercial\",\"StartTicks\":5,\"EndTicks\":9},\
                {\"Type\":\"Preview\",\"StartTicks\":50,\"EndTicks\":50}],\
                \"TotalRecordCount\":5,\"StartIndex\":0}",
            ),
            _ => Response::status(404),
        }
    });
    let j = Jellyfin::new("jf", "J", &server.base, "dev");
    j.login("u", "p").unwrap();
    let list = pollster::block_on(
        Provider::segments(&j)
            .unwrap()
            .segments(&Ctx::default(), &MediaId::new("jf", id)),
    )
    .unwrap();
    let kinds: Vec<_> = list.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        [SegmentKind::Recap, SegmentKind::Intro, SegmentKind::Credits]
    );
    let intro = segment_at(&list, SegmentKind::Intro, 4.0).unwrap();
    assert_eq!((intro.start_secs, intro.end_secs), (3.0, 10.0));
    let credits = segment_at(&list, SegmentKind::Credits, 25.0).unwrap();
    assert_eq!((credits.start_secs, credits.end_secs), (20.0, 30.0));
    assert!(segment_at(&list, SegmentKind::Intro, 15.0).is_none());
}

#[test]
fn play_session_reports_show_on_the_server_and_stop_saves_the_position() {
    let Some((j, url)) = server("tvbench-test-session") else {
        return;
    };
    let user = env("TVBENCH_JELLYFIN_USER").unwrap();
    let pw = env("TVBENCH_JELLYFIN_PASSWORD").unwrap();
    let id = movie(&j);
    let s = Provider::play_session(&j).unwrap();
    let ctx = Ctx::default();
    let state = |p: f64, paused: bool| SessionState {
        position_secs: p,
        paused,
    };

    pollster::block_on(s.started(&ctx, &id, state(0.0, false))).unwrap();
    let sessions = server_get(&url, &user, &pw, "/Sessions");
    let mine = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["DeviceId"].as_str() == Some("tvbench-test-session"))
        .expect("session for this device");
    assert_eq!(mine["NowPlayingItem"]["Id"].as_str(), Some(id.id.as_str()));

    pollster::block_on(s.progressed(&ctx, &id, state(12.0, true))).unwrap();
    let sessions = server_get(&url, &user, &pw, "/Sessions");
    let mine = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["DeviceId"].as_str() == Some("tvbench-test-session"))
        .unwrap();
    assert_eq!(
        mine["PlayState"]["PositionTicks"].as_u64(),
        Some(120_000_000)
    );
    assert_eq!(mine["PlayState"]["IsPaused"].as_bool(), Some(true));

    pollster::block_on(s.stopped(&ctx, &id, state(15.0, false))).unwrap();
    let sessions = server_get(&url, &user, &pw, "/Sessions");
    let gone = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["DeviceId"].as_str() == Some("tvbench-test-session"))
        .is_none_or(|x| x["NowPlayingItem"].is_null());
    assert!(gone, "now playing must clear after stop");
    let d = pollster::block_on(Provider::details(&j).unwrap().details(&ctx, &id)).unwrap();
    assert_eq!(d.item.resume_secs, Some(15));
}

#[test]
fn a_truehd_default_asks_the_server_for_the_playable_audio_track() {
    let Some(url) = env("TVBENCH_JELLYFIN_ATMOS_URL") else {
        return;
    };
    let (user, pw) = (
        env("TVBENCH_JELLYFIN_USER").unwrap(),
        env("TVBENCH_JELLYFIN_PASSWORD").unwrap(),
    );
    let j = Jellyfin::new("jf", "Jellyfin test", &url, "tvbench-test-atmos");
    j.login(&user, &pw).unwrap();
    let page = pollster::block_on(Provider::browse(&j).unwrap().row_items(
        &Ctx::default(),
        "movies",
        PageRequest::first(50),
    ))
    .unwrap();
    let id = page
        .items
        .into_iter()
        .find(|i| i.title.starts_with("Atmos Test"))
        .expect("atmos movie")
        .id;
    let q = Provider::quality(&j).unwrap();
    let (stream, info) =
        pollster::block_on(q.stream_with(&Ctx::default(), &id, "direct", 0)).unwrap();
    assert!(
        stream.url.contains("AudioStreamIndex=2"),
        "url was {}",
        stream.url
    );
    assert_eq!(info.audio_codec.as_deref(), Some("aac"));
    assert!(info.reason.is_some());
    let (status, body, _) = get_bytes(&stream.url);
    assert_eq!(status, 200);
    assert!(!body.is_empty());
}

#[test]
fn the_recorded_sessions_shape_gives_a_transcode_report_with_the_reason() {
    let raw = include_str!("fixtures/jellyfin_sessions_transcode.json");
    let v: serde_json::Value = serde_json::from_str(raw).unwrap();
    let report =
        Jellyfin::report_from_sessions(&v["Sessions"], "x", "93e43585-f0a2-aee5-c3fc-d27371d47313");
    assert_eq!(report.method, Some(PlayMethod::Transcode));
    assert_eq!(report.video_direct, Some(true));
    assert_eq!(report.audio_direct, Some(true));
    assert_eq!(report.container.as_deref(), Some("ts"));
    assert_eq!(report.bitrate, Some(1_058_800));
    assert_eq!(report.reasons, ["ContainerNotSupported"]);
    assert_eq!(report.hardware, None);
    let other = Jellyfin::report_from_sessions(&v["Sessions"], "another-box", "93e4");
    assert_eq!(other, PlayReport::unknown());
}

#[test]
fn a_live_transcode_session_reports_its_method_and_reasons() {
    let Some((j, _)) = server("tvbench-test-report") else {
        return;
    };
    let id = movie(&j);
    let q = Provider::quality(&j).unwrap();
    let ctx = Ctx::default();
    let (stream, info) = pollster::block_on(q.stream_with(&ctx, &id, "4", 0)).unwrap();
    assert_eq!(get_bytes(&stream.url).0, 200);
    let s = Provider::play_session(&j).unwrap();
    let state = SessionState {
        position_secs: 1.0,
        paused: false,
    };
    pollster::block_on(s.started(&ctx, &id, state)).unwrap();
    pollster::block_on(s.progressed(&ctx, &id, state)).unwrap();
    let report = pollster::block_on(Provider::play_report(&j, &ctx, &id)).unwrap();
    pollster::block_on(s.stopped(&ctx, &id, state)).unwrap();
    assert_eq!(report.method, Some(info.method));
    if info.method == PlayMethod::Transcode {
        assert!(!report.reasons.is_empty());
    }
    assert!(report.video_codec.is_some() || info.method == PlayMethod::DirectPlay);
}
