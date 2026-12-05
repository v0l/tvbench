use tv_core::setup::{ApiError, QuickConnectState, ServerApi};
use tv_providers::jellyfin_setup::JellyfinSetup;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn target() -> Option<(String, String, String)> {
    Some((
        env("TVBENCH_JELLYFIN_URL")?,
        env("TVBENCH_JELLYFIN_USER")?,
        env("TVBENCH_JELLYFIN_PASSWORD")?,
    ))
}

fn dead_broadcast() -> std::net::SocketAddr {
    "127.0.0.1:9".parse().unwrap()
}

fn api() -> JellyfinSetup {
    JellyfinSetup::with_broadcast("tvbench-test-setup", dead_broadcast())
}

fn authorize(base: &str, token: &str, code: &str) {
    let r = ureq::post(&format!("{base}/QuickConnect/Authorize"))
        .query("code", code)
        .header(
            "Authorization",
            &format!(
                "MediaBrowser Client=\"tvbench-test\", Device=\"t\", DeviceId=\"tvbench-test-approver\", Version=\"1\", Token=\"{token}\""
            ),
        )
        .send_empty();
    assert!(r.is_ok(), "authorize failed: {r:?}");
}

#[test]
fn probe_reads_the_public_info_of_a_real_server() {
    let Some((url, _, _)) = target() else {
        eprintln!("skipped: set TVBENCH_JELLYFIN_URL, _USER and _PASSWORD");
        return;
    };
    let server = api().probe(&url).unwrap();
    assert_eq!(server.address, url);
    assert!(!server.id.is_empty());
    assert!(!server.name.is_empty());
}

#[test]
fn probe_of_a_closed_port_is_unreachable() {
    let err = api().probe("http://127.0.0.1:1").unwrap_err();
    assert!(matches!(err, ApiError::Unreachable(_)), "{err:?}");
}

#[test]
fn password_login_returns_a_token_and_a_wrong_password_is_rejected() {
    let Some((url, user, pw)) = target() else {
        return;
    };
    let session = api().login(&url, &user, &pw).unwrap();
    assert!(!session.token.is_empty());
    assert_eq!(session.user_name, user);
    let err = api().login(&url, &user, "definitely-wrong").unwrap_err();
    assert!(matches!(err, ApiError::Rejected(_)), "{err:?}");
}

#[test]
fn quick_connect_goes_from_pending_to_a_session_once_approved() {
    let Some((url, user, pw)) = target() else {
        return;
    };
    let api = api();
    let owner = api.login(&url, &user, &pw).unwrap();
    let ticket = api.quick_connect_start(&url).unwrap();
    assert_eq!(ticket.code.len(), 6);
    assert_eq!(
        api.quick_connect_poll(&url, &ticket.secret).unwrap(),
        QuickConnectState::Pending
    );
    authorize(&url, &owner.token, &ticket.code);
    assert_eq!(
        api.quick_connect_poll(&url, &ticket.secret).unwrap(),
        QuickConnectState::Authorized
    );
    let session = api.quick_connect_session(&url, &ticket.secret).unwrap();
    assert_eq!(session.user_id, owner.user_id);
    assert!(!session.token.is_empty());
}

#[test]
fn an_unknown_quick_connect_secret_reads_as_expired() {
    let Some((url, _, _)) = target() else {
        return;
    };
    let state = api().quick_connect_poll(&url, "deadbeef").unwrap();
    assert_eq!(state, QuickConnectState::Expired);
}
