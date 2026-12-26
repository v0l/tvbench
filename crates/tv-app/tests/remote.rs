use glass_bench_core::focus::Key;
use lumina_video_core::player_api::PlayerEvent;
use tv_app::app::{App, RemoteLink};
use tv_app::playback::Phase;
use tv_remote::service::{Request, Response, Service, os_rng};

fn app() -> (App, std::sync::Arc<Service>) {
    let service = std::sync::Arc::new(Service::new(os_rng(), None));
    let mut a = App::new();
    a.wait_loaded();
    a.attach_remote(RemoteLink {
        service: service.clone(),
        url: "http://192.168.1.20:8095".into(),
    });
    (a, service)
}

fn post(s: &Service, token: &str, body: &str) -> Response {
    s.handle(&Request {
        method: "POST".into(),
        path: "/api/command".into(),
        bearer: Some(token.into()),
        body: body.as_bytes().to_vec(),
    })
}

fn pair(s: &Service) -> String {
    let r = s.handle(&Request {
        method: "POST".into(),
        path: "/api/pair".into(),
        bearer: None,
        body: format!(r#"{{"code":"{}"}}"#, s.code()).into_bytes(),
    });
    assert_eq!(r.status, 200);
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
    v["token"].as_str().unwrap().to_string()
}

#[test]
fn the_phone_toggles_the_stats_overlay_and_sees_whether_it_is_on() {
    let (mut a, s) = app();
    let t = pair(&s);
    a.step(1.0 / 60.0);
    assert!(!a.debug_osd.shown);
    assert!(!a.remote_status().stats);
    for on in [true, false, true] {
        post(&s, &t, r#"{"cmd":"stats"}"#);
        a.step(1.0 / 60.0);
        assert_eq!(
            a.debug_osd.shown, on,
            "the phone button does what the red key does"
        );
        assert_eq!(a.remote_status().stats, on, "and the page is told");
    }
    let mut by_key = App::new();
    by_key.wait_loaded();
    by_key.toggle_debug_osd();
    assert_eq!(by_key.debug_osd.shown, a.debug_osd.shown);
}

#[test]
fn phone_keys_move_focus_like_the_remote() {
    let (mut a, s) = app();
    let t = pair(&s);
    let before = a.screen_name();
    post(&s, &t, r#"{"cmd":"key","key":"down"}"#);
    post(&s, &t, r#"{"cmd":"key","key":"right"}"#);
    a.step(1.0 / 60.0);
    let mut b = App::new();
    b.wait_loaded();
    b.press(Key::Down);
    b.press(Key::Right);
    b.step(1.0 / 60.0);
    assert_eq!(a.screen_name(), before);
    assert_eq!(a.focus_amount(1, 0), b.focus_amount(1, 0));
    assert_eq!(a.focus_amount(1, 1), b.focus_amount(1, 1));
}

#[test]
fn phone_up_reaches_the_menu_like_the_remote() {
    let (mut a, s) = app();
    let t = pair(&s);
    post(&s, &t, r#"{"cmd":"key","key":"up"}"#);
    a.step(1.0 / 60.0);
    assert!(a.menu_has_focus());
    post(&s, &t, r#"{"cmd":"key","key":"down"}"#);
    a.step(1.0 / 60.0);
    assert!(!a.menu_has_focus());
}

#[test]
fn phone_up_reaches_the_menu_and_down_returns_to_content() {
    let (mut a, s) = app();
    let t = pair(&s);
    let cell = a.focused().unwrap();
    post(&s, &t, r#"{"cmd":"key","key":"up"}"#);
    a.step(1.0 / 60.0);
    assert!(a.menu_has_focus());
    post(&s, &t, r#"{"cmd":"key","key":"down"}"#);
    a.step(1.0 / 60.0);
    assert!(!a.menu_has_focus());
    assert_eq!(a.focused(), Some(cell));
}

#[test]
fn phone_text_opens_search_and_types() {
    let (mut a, s) = app();
    let t = pair(&s);
    post(&s, &t, r#"{"cmd":"text","text":"orch"}"#);
    a.step(1.0 / 60.0);
    assert_eq!(a.screen_name(), "search");
    assert!(a.in_search());
    assert!(
        s.handle(&Request {
            method: "GET".into(),
            path: "/api/state".into(),
            bearer: Some(t.clone()),
            body: vec![],
        })
        .body
        .starts_with(br#"{"text_entry":true"#)
    );
    post(&s, &t, r#"{"cmd":"backspace"}"#);
    a.step(1.0 / 60.0);
    assert!(a.in_search());
}

#[test]
fn phone_play_pause_and_volume_reach_the_player() {
    let (mut a, s) = app();
    let t = pair(&s);
    a.use_fake_player();
    a.press(Key::Select);
    a.wait_loaded();
    a.fake_event(PlayerEvent::Duration(600.0));
    a.fake_event(PlayerEvent::Position(5.0));
    a.step(1.0 / 60.0);
    assert_eq!(a.playback_phase(), Some(Phase::Playing));
    post(&s, &t, r#"{"cmd":"play_pause"}"#);
    post(&s, &t, r#"{"cmd":"volume","delta":-40}"#);
    post(&s, &t, r#"{"cmd":"mute"}"#);
    a.step(1.0 / 60.0);
    let actions = a.fake_actions();
    assert!(actions.contains(&"pause".to_string()), "{actions:?}");
    assert!(actions.contains(&"volume 60".to_string()), "{actions:?}");
    assert!(actions.contains(&"muted true".to_string()), "{actions:?}");
    assert_eq!(a.remote_status().volume, 60);
    assert!(a.remote_status().muted);
}

#[test]
fn phone_cannot_drive_the_app_without_pairing() {
    let (mut a, s) = app();
    post(&s, "bogus", r#"{"cmd":"text","text":"x"}"#);
    a.step(1.0 / 60.0);
    assert_ne!(a.screen_name(), "search");
}

mod socket {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;

    use glass_bench_core::focus::Key;
    use tv_app::app::{App, RemoteLink};
    use tv_app::remote_boot::{bind_address, start};
    use tv_app::stage::Stage;
    use tv_remote::Remote;

    fn http(port: u16, method: &str, path: &str, token: Option<&str>, body: &str) -> (u16, String) {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let auth = token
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

    fn qr_link(app: &App) -> String {
        app.panel_rows()
            .first()
            .map(|r| r.value.clone())
            .unwrap_or_default()
    }

    fn code_on_the_remote_page(app: &mut App, st: &mut Stage) -> String {
        for _ in 0..6 {
            app.settle(0.5);
            st.begin_frame(1.0 / 60.0);
            let _ = app.paint(st, 1920.0, 1080.0);
        }
        let p = app.paint(st, 1920.0, 1080.0);
        st.r.measured_text_boxes(&p)
            .into_iter()
            .find_map(|b| b.0.strip_prefix("Code ").map(String::from))
            .expect("the phone remote page shows the pairing code")
    }

    #[test]
    fn the_settings_row_opens_a_page_whose_qr_code_pairs_a_phone_by_itself() {
        let mut st =
            Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap())).unwrap();
        let remote = Remote::start("127.0.0.1:0", None).unwrap();
        let mut a = App::new();
        a.wait_loaded();
        let url = format!("http://192.168.1.20:{}", remote.port);
        a.attach_remote(RemoteLink {
            service: remote.service.clone(),
            url: url.clone(),
        });
        a.open_tab(tv_app::nav::Destination::Settings.index());
        a.go_to_settings_row(tv_app::view_settings::Pref::Remote);
        assert!(!a.panel_open());
        a.press(Key::Select);
        assert!(a.panel_open(), "Select on the row opens the page");
        let code = remote.service.code();
        assert_eq!(code_on_the_remote_page(&mut a, &mut st), code);
        let link = format!("{url}/#pair={code}");
        assert_eq!(
            qr_link(&a),
            link,
            "the code on screen encodes the link with the pairing code"
        );
        assert!(glass_bench_ui::QrModules::new(&link).is_some());
        let painted = a.paint(&mut st, 1920.0, 1080.0);
        let boxes = st.r.measured_text_boxes(&painted);
        assert!(
            boxes.iter().any(|b| b.0 == url),
            "the address is shown to type by hand"
        );
        assert!(
            boxes.iter().any(|b| b.0.contains("Plain HTTP")),
            "the page says the remote is plain HTTP on the LAN: {:?}",
            boxes.iter().map(|b| b.0.clone()).collect::<Vec<_>>()
        );

        let (status, _) = http(
            remote.port,
            "POST",
            "/api/pair",
            None,
            &format!(r#"{{"code":"{code}"}}"#),
        );
        assert_eq!(status, 200);
        let fresh = remote.service.code();
        assert_ne!(fresh, code);
        assert_eq!(
            code_on_the_remote_page(&mut a, &mut st),
            fresh,
            "a used code is replaced on screen"
        );
        assert_eq!(qr_link(&a), format!("{url}/#pair={fresh}"));
        let painted = a.paint(&mut st, 1920.0, 1080.0);
        let boxes = st.r.measured_text_boxes(&painted);
        assert!(
            boxes.iter().any(|b| b.0.contains("1 phone is paired")),
            "{:?}",
            boxes.iter().map(|b| b.0.clone()).collect::<Vec<_>>()
        );

        a.press(Key::Select);
        assert_eq!(
            remote.service.paired_count(),
            0,
            "Select forgets the phones"
        );
        assert!(a.panel_open());
    }

    #[test]
    fn pair_with_the_code_on_the_settings_row_and_drive_the_app_over_a_socket() {
        let mut st =
            Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap())).unwrap();
        let remote = Remote::start("127.0.0.1:0", None).unwrap();
        let port = remote.port;
        let mut a = App::new();
        a.wait_loaded();
        a.attach_remote(RemoteLink {
            service: remote.service.clone(),
            url: remote.url(),
        });
        a.open_tab(tv_app::nav::Destination::Settings.index());
        a.go_to_settings_row(tv_app::view_settings::Pref::Remote);
        a.press(Key::Select);
        let code = code_on_the_remote_page(&mut a, &mut st);
        assert_eq!(code, remote.service.code());
        a.press(Key::Back);

        assert_eq!(
            http(port, "POST", "/api/pair", None, r#"{"code":"1"}"#).0,
            403
        );
        let (status, body) = http(
            port,
            "POST",
            "/api/pair",
            None,
            &format!(r#"{{"code":"{code}"}}"#),
        );
        assert_eq!(status, 200);
        let token = serde_json::from_str::<serde_json::Value>(&body).unwrap()["token"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(remote.service.code(), code);

        a.open_tab(1);
        a.wait_loaded();
        a.settle(1.0);
        let mut reference = App::new();
        reference.wait_loaded();
        reference.settle(1.0);
        let before = (a.focus_amount(1, 0), a.focus_amount(1, 1));
        assert_eq!(
            before,
            (reference.focus_amount(1, 0), reference.focus_amount(1, 1))
        );
        for key in ["down", "right"] {
            let body = format!(r#"{{"cmd":"key","key":"{key}"}}"#);
            assert_eq!(
                http(port, "POST", "/api/command", Some(&token), &body).0,
                200
            );
        }
        reference.press(glass_bench_core::focus::Key::Down);
        reference.press(glass_bench_core::focus::Key::Right);
        a.step(1.0 / 60.0);
        a.settle(1.0);
        reference.settle(1.0);
        let after = (a.focus_amount(1, 0), a.focus_amount(1, 1));
        assert_eq!(
            after,
            (reference.focus_amount(1, 0), reference.focus_amount(1, 1))
        );
        assert_ne!(after, before);

        let typed = r#"{"cmd":"text","text":"orchestra"}"#;
        assert_eq!(
            http(port, "POST", "/api/command", Some(&token), typed).0,
            200
        );
        a.step(1.0 / 60.0);
        a.wait_loaded();
        a.settle(1.0);
        assert_eq!(a.screen_name(), "search");
        assert!(
            a.search_results().iter().any(|t| t.contains("Orchestra")),
            "{:?}",
            a.search_results()
        );
        let (_, state) = http(port, "GET", "/api/state", Some(&token), "");
        assert!(state.contains(r#""text_entry":true"#), "{state}");
    }

    #[test]
    fn remote_off_binds_nothing_and_the_default_is_every_interface() {
        assert_eq!(bind_address(Some("0"), None), None);
        assert_eq!(bind_address(Some("0"), Some("1.2.3.4:1")), None);
        assert_eq!(bind_address(None, None).as_deref(), Some("0.0.0.0:8095"));
        assert_eq!(
            bind_address(Some("1"), Some("127.0.0.1:0")).as_deref(),
            Some("127.0.0.1:0")
        );
        assert!(start(None, None).is_none());
        let link = start(bind_address(None, Some("127.0.0.1:0")), None).unwrap();
        assert_eq!(link.service.paired_count(), 0);
    }
}
