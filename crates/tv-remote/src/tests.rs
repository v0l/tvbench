use std::io::{Read, Write};
use std::net::TcpStream;

use crate::protocol::*;
use crate::server::{parse_request, write_response};
use crate::service::{Request, Service};
use crate::{Command, Remote, RemoteKey};

fn counter(seed: u64) -> crate::service::Rng {
    let mut n = seed;
    Box::new(move || {
        n += 1;
        n
    })
}

fn svc() -> Service {
    Service::new(counter(41), None)
}

fn req(method: &str, path: &str, bearer: Option<&str>, body: &str) -> Request {
    Request {
        method: method.into(),
        path: path.into(),
        bearer: bearer.map(String::from),
        body: body.as_bytes().to_vec(),
    }
}

fn pair(s: &Service, code: &str) -> crate::service::Response {
    s.handle(&req(
        "POST",
        "/api/pair",
        None,
        &format!(r#"{{"code":"{code}"}}"#),
    ))
}

fn paired(s: &Service) -> String {
    let r = pair(s, &s.code());
    assert_eq!(r.status, 200);
    serde_json::from_slice::<PairReply>(&r.body).unwrap().token
}

#[test]
fn the_link_for_a_phone_carries_the_code_where_the_page_reads_it() {
    let s = svc();
    let link = crate::protocol::pair_link("http://192.168.1.20:8095", &s.code());
    assert_eq!(link, format!("http://192.168.1.20:8095/#pair={}", s.code()));
    assert_eq!(
        crate::protocol::pair_link("http://192.168.1.20:8095/", "482913"),
        "http://192.168.1.20:8095/#pair=482913"
    );
    let page = String::from_utf8_lossy(crate::web::asset("/assets/app.js").unwrap().1);
    assert!(
        page.contains(&format!("\"{}\"", crate::protocol::PAIR_KEY)),
        "the built page does not read the pair key from the link"
    );
}

#[test]
fn code_is_six_digits() {
    let s = svc();
    assert_eq!(s.code().len(), CODE_DIGITS);
    assert!(s.code().chars().all(|c| c.is_ascii_digit()));
}

#[test]
fn pairing_with_the_right_code_gives_a_token_and_rotates_the_code() {
    let s = svc();
    let first = s.code();
    let token = paired(&s);
    assert_eq!(token.len(), 32);
    assert_ne!(s.code(), first);
    assert_eq!(s.paired_count(), 1);
    assert_eq!(pair(&s, &first).status, 403);
}

#[test]
fn code_with_spaces_is_accepted() {
    let s = svc();
    let c = s.code();
    let spaced = format!("{} {}", &c[..3], &c[3..]);
    assert_eq!(pair(&s, &spaced).status, 200);
}

#[test]
fn wrong_code_is_refused_and_rotates_after_too_many() {
    let s = svc();
    let real = s.code();
    for _ in 0..MAX_FAILURES - 1 {
        assert_eq!(pair(&s, "000000x").status, 403);
    }
    assert_eq!(s.code(), real);
    assert_eq!(pair(&s, "x").status, 429);
    assert_ne!(s.code(), real);
    assert_eq!(pair(&s, &real).status, 403);
    assert_eq!(s.paired_count(), 0);
}

#[test]
fn commands_need_a_token() {
    let s = svc();
    let body = r#"{"cmd":"play_pause"}"#;
    assert_eq!(
        s.handle(&req("POST", "/api/command", None, body)).status,
        401
    );
    assert_eq!(
        s.handle(&req("POST", "/api/command", Some("nope"), body))
            .status,
        401
    );
    assert_eq!(s.handle(&req("GET", "/api/state", None, "")).status, 401);
    assert!(s.drain().is_empty());
}

#[test]
fn commands_reach_the_queue_in_order() {
    let s = svc();
    let t = paired(&s);
    for body in [
        r#"{"cmd":"key","key":"up"}"#,
        r#"{"cmd":"key","key":"home"}"#,
        r#"{"cmd":"text","text":"abc"}"#,
        r#"{"cmd":"backspace"}"#,
        r#"{"cmd":"play_pause"}"#,
        r#"{"cmd":"volume","delta":5}"#,
        r#"{"cmd":"mute"}"#,
        r#"{"cmd":"power"}"#,
        r#"{"cmd":"info"}"#,
        r#"{"cmd":"stats"}"#,
    ] {
        assert_eq!(
            s.handle(&req("POST", "/api/command", Some(&t), body))
                .status,
            200,
            "{body}"
        );
    }
    assert_eq!(
        s.drain(),
        vec![
            Command::Key { key: RemoteKey::Up },
            Command::Key {
                key: RemoteKey::Home
            },
            Command::Text { text: "abc".into() },
            Command::Backspace,
            Command::PlayPause,
            Command::Volume { delta: 5 },
            Command::Mute,
            Command::Power,
            Command::Info,
            Command::Stats,
        ]
    );
    assert!(s.drain().is_empty());
}

#[test]
fn bad_commands_are_rejected() {
    let s = svc();
    let t = paired(&s);
    for body in [
        "",
        "{}",
        r#"{"cmd":"reboot"}"#,
        r#"{"cmd":"key","key":"power"}"#,
        r#"{"cmd":"text","text":"\n\t"}"#,
        r#"{"cmd":"volume"}"#,
    ] {
        assert_eq!(
            s.handle(&req("POST", "/api/command", Some(&t), body))
                .status,
            400,
            "{body}"
        );
    }
    assert!(s.drain().is_empty());
}

#[test]
fn text_is_stripped_and_volume_is_clamped() {
    let s = svc();
    let t = paired(&s);
    let long = "a".repeat(MAX_TEXT * 2);
    s.handle(&req(
        "POST",
        "/api/command",
        Some(&t),
        &format!(r#"{{"cmd":"text","text":"{long}"}}"#),
    ));
    s.handle(&req(
        "POST",
        "/api/command",
        Some(&t),
        r#"{"cmd":"text","text":"hi\u0007 there"}"#,
    ));
    s.handle(&req(
        "POST",
        "/api/command",
        Some(&t),
        r#"{"cmd":"volume","delta":100000}"#,
    ));
    let got = s.drain();
    assert_eq!(
        got[0],
        Command::Text {
            text: "a".repeat(MAX_TEXT)
        }
    );
    assert_eq!(
        got[1],
        Command::Text {
            text: "hi there".into()
        }
    );
    assert_eq!(got[2], Command::Volume { delta: 100 });
}

#[test]
fn no_remote_endpoint_can_write_the_power_request_file() {
    for (name, source) in [
        ("protocol", include_str!("protocol.rs")),
        ("server", include_str!("server.rs")),
        ("service", include_str!("service.rs")),
        ("web", include_str!("web.rs")),
    ] {
        for needle in [
            "power-request",
            "power_request",
            "/run/tvbench",
            "PowerAction",
        ] {
            assert!(!source.contains(needle), "{name}.rs mentions {needle}");
        }
    }
    let s = svc();
    let t = paired(&s);
    let r = s.handle(&req("POST", "/api/command", Some(&t), r#"{"cmd":"power"}"#));
    assert_eq!(r.status, 200);
    assert_eq!(s.drain(), vec![Command::Power]);
    for body in [
        r#"{"cmd":"poweroff"}"#,
        r#"{"cmd":"power","action":"poweroff"}"#,
        r#"{"cmd":"reboot"}"#,
    ] {
        let r = s.handle(&req("POST", "/api/command", Some(&t), body));
        if r.status == 200 {
            assert_eq!(s.drain(), vec![Command::Power], "{body}");
        } else {
            assert_eq!(r.status, 400, "{body}");
        }
    }
}

#[test]
fn queue_is_bounded() {
    let s = svc();
    let t = paired(&s);
    let mut last = 0;
    for _ in 0..MAX_QUEUE + 5 {
        last = s
            .handle(&req("POST", "/api/command", Some(&t), r#"{"cmd":"mute"}"#))
            .status;
    }
    assert_eq!(last, 503);
    assert_eq!(s.drain().len(), MAX_QUEUE);
}

#[test]
fn state_reports_what_the_tv_published() {
    let s = svc();
    let t = paired(&s);
    s.set_status(Status {
        text_entry: true,
        playing: true,
        volume: 35,
        muted: false,
        stats: true,
    });
    let r = s.handle(&req("GET", "/api/state", Some(&t), ""));
    assert_eq!(r.status, 200);
    let got: Status = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(
        got,
        Status {
            text_entry: true,
            playing: true,
            volume: 35,
            muted: false,
            stats: true,
        }
    );
}

#[test]
fn old_clients_see_missing_status_fields_as_defaults() {
    let got: Status = serde_json::from_str(r#"{"playing":true}"#).unwrap();
    assert!(got.playing);
    assert_eq!(got.volume, 0);
}

#[test]
fn pairing_survives_a_restart_and_can_be_forgotten() {
    let dir = std::env::temp_dir().join(format!("tvremote-{}", std::process::id()));
    let path = dir.join("paired.json");
    let _ = std::fs::remove_dir_all(&dir);
    let s = Service::new(counter(1), Some(path.clone()));
    let t = paired(&s);
    let again = Service::new(counter(500), Some(path.clone()));
    let r = again.handle(&req("POST", "/api/command", Some(&t), r#"{"cmd":"mute"}"#));
    assert_eq!(r.status, 200);
    again.forget_all();
    let third = Service::new(counter(900), Some(path));
    assert_eq!(third.paired_count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn serves_the_web_app_and_rejects_unknown_paths() {
    let s = svc();
    let index = s.handle(&req("GET", "/", None, ""));
    assert_eq!(index.status, 200);
    assert!(index.content_type.starts_with("text/html"));
    assert!(String::from_utf8_lossy(&index.body).contains("tvbench remote"));
    assert_eq!(
        s.handle(&req("GET", "/assets/app.js", None, "")).status,
        200
    );
    assert_eq!(
        s.handle(&req("GET", "/assets/app.css", None, "")).status,
        200
    );
    assert_eq!(s.handle(&req("GET", "/etc/passwd", None, "")).status, 404);
    assert_eq!(s.handle(&req("GET", "/api/other", None, "")).status, 404);
    assert_eq!(s.handle(&req("GET", "/api/pair", None, "")).status, 405);
}

#[test]
fn parses_http_requests_and_refuses_oversize_bodies() {
    let raw = b"POST /api/command HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer tok\r\nContent-Length: 4\r\n\r\nabcd";
    let r = parse_request(&mut &raw[..]).unwrap();
    assert_eq!(r.method, "POST");
    assert_eq!(r.bearer.as_deref(), Some("tok"));
    assert_eq!(r.body, b"abcd");
    let big = format!(
        "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        MAX_BODY + 1
    );
    assert!(parse_request(&mut big.as_bytes()).is_none());
    assert!(parse_request(&mut &b"garbage"[..]).is_none());
}

#[test]
fn response_has_length_and_no_store() {
    let s = svc();
    let r = s.handle(&req("GET", "/api/other", None, ""));
    let mut out = Vec::new();
    write_response(&mut out, &r).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with("HTTP/1.1 404 Not Found"));
    assert!(text.contains("Cache-Control: no-store"));
    assert!(text.contains(&format!("Content-Length: {}", r.body.len())));
}

fn http(port: u16, method: &str, path: &str, bearer: Option<&str>, body: &str) -> (u16, String) {
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let auth = bearer
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    write!(
        c,
        "{method} {path} HTTP/1.1\r\nHost: x\r\n{auth}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut out = String::new();
    c.read_to_string(&mut out).unwrap();
    let status = out[9..12].parse().unwrap();
    let body = out
        .split_once("\r\n\r\n")
        .map(|x| x.1.to_string())
        .unwrap_or_default();
    (status, body)
}

#[test]
fn full_pairing_flow_over_a_real_socket() {
    let r = Remote::start("127.0.0.1:0", None).unwrap();
    let port = r.port;
    assert_eq!(
        http(port, "POST", "/api/command", None, r#"{"cmd":"mute"}"#).0,
        401
    );
    assert_eq!(
        http(port, "POST", "/api/pair", None, r#"{"code":"1"}"#).0,
        403
    );
    let code = r.service.code();
    let (st, body) = http(
        port,
        "POST",
        "/api/pair",
        None,
        &format!(r#"{{"code":"{code}"}}"#),
    );
    assert_eq!(st, 200);
    let token = serde_json::from_str::<PairReply>(&body).unwrap().token;
    let (st, _) = http(
        port,
        "POST",
        "/api/command",
        Some(&token),
        r#"{"cmd":"key","key":"select"}"#,
    );
    assert_eq!(st, 200);
    assert_eq!(
        r.service.drain(),
        vec![Command::Key {
            key: RemoteKey::Select
        }]
    );
    let (st, page) = http(port, "GET", "/", None, "");
    assert_eq!(st, 200);
    assert!(page.contains("<div id=\"app\">"));
}

#[test]
fn a_refused_command_does_not_wake_the_app() {
    let s = svc();
    let woke = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = woke.clone();
    s.on_command(move || {
        w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    let body = r#"{"cmd":"play_pause"}"#;
    assert_eq!(
        s.handle(&req("POST", "/api/command", None, body)).status,
        401
    );
    assert_eq!(
        s.handle(&req("POST", "/api/command", Some("nope"), body))
            .status,
        401
    );
    assert_eq!(woke.load(std::sync::atomic::Ordering::SeqCst), 0);
    let t = paired(&s);
    assert_eq!(
        s.handle(&req("POST", "/api/command", Some(&t), body))
            .status,
        200
    );
    assert_eq!(woke.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn extra_connections_get_503_while_the_cap_is_full() {
    let r = Remote::start("127.0.0.1:0", None).unwrap();
    let port = r.port;
    let mut held = Vec::new();
    for _ in 0..crate::protocol::MAX_CONNECTIONS {
        held.push(TcpStream::connect(("127.0.0.1", port)).unwrap());
    }
    let mut full = None;
    for _ in 0..200 {
        let (st, _) = http(port, "GET", "/", None, "");
        if st == 503 {
            full = Some(st);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(full, Some(503));
    drop(held);
    let mut ok = None;
    for _ in 0..200 {
        let (st, _) = http(port, "GET", "/", None, "");
        if st == 200 {
            ok = Some(st);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(ok, Some(200));
}
