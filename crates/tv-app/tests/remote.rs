use tv_app::app::{App, RemoteLink};
use tv_app::playback::Phase;
use tv_app::player::PlayerEvent;
use tv_core::focus::Key;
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
