use std::sync::Arc;
use std::time::{Duration, Instant};

use tv_app::app::App;
use tv_app::setup_boot;
use tv_core::focus::Key;
use tv_core::setup::fakes::{FakeNetwork, FakeServer};
use tv_core::setup::{Network, Screen, ServerApi, store};
use tv_providers::jellyfin_setup::JellyfinSetup;

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-appsetup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn wait(app: &mut App, what: &str, f: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !f(app) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "timed out: {what}"
        );
        app.step(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn env(n: &str) -> Option<String> {
    std::env::var(n).ok().filter(|v| !v.is_empty())
}

#[test]
fn setup_with_fakes_ends_on_home_and_a_later_boot_skips_setup() {
    let dir = temp("fakes");
    let api = Arc::new(FakeServer::new(vec![FakeServer::sample()]));
    let runner = setup_boot::runner(Arc::new(FakeNetwork::wired()), api, dir.clone());
    let mut app = App::new();
    app.begin_setup(runner);
    assert!(app.in_setup());
    wait(&mut app, "code", |a| {
        matches!(
            a.setup_screen(),
            Some(Screen::QuickConnect { code: Some(_), .. })
        )
    });
    wait(&mut app, "home", |a| !a.in_setup());
    assert_eq!(app.screen_name(), "home");
    assert!(store::is_configured(&dir));
    let toml = std::fs::read_to_string(dir.join("providers.toml")).unwrap();
    assert!(!toml.contains("token-1"));
    let creds = std::fs::read_to_string(dir.join("credentials.json")).unwrap();
    assert!(creds.contains("token-1"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_cable_whose_carrier_arrives_after_the_first_frame_ends_in_discovery() {
    struct DirNet(std::path::PathBuf, FakeNetwork);
    impl Network for DirNet {
        fn has_ethernet(&self) -> bool {
            tv_app::setup_net::carrier_on(&self.0)
        }
        fn scan(&self) -> Result<Vec<tv_core::setup::WifiNetwork>, String> {
            self.1.scan()
        }
        fn connect(&self, ssid: &str, password: Option<&str>) -> Result<(), String> {
            self.1.connect(ssid, password)
        }
    }
    let dir = temp("carrier");
    let sys = dir.join("sys_class_net");
    std::fs::create_dir_all(sys.join("end0")).unwrap();
    std::fs::write(sys.join("end0/carrier"), "0\n").unwrap();
    let net = Arc::new(DirNet(sys.clone(), FakeNetwork::wireless("pw")));
    let api = Arc::new(FakeServer::new(vec![FakeServer::sample()]));
    let runner = setup_boot::runner(net, api, dir.join("cfg"));
    let mut app = App::new();
    app.begin_setup(runner);
    for _ in 0..4 {
        app.step(1.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!matches!(
        app.setup_screen(),
        Some(Screen::Discovering | Screen::QuickConnect { .. })
    ));
    std::fs::write(sys.join("end0/carrier"), "1\n").unwrap();
    let start = Instant::now();
    while !matches!(
        app.setup_screen(),
        Some(Screen::QuickConnect { code: Some(_), .. })
    ) {
        assert!(start.elapsed() < Duration::from_secs(20), "no discovery");
        app.step(1.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn remote_keys_alone_drive_the_user_and_password_path() {
    let dir = temp("keys");
    let mut fake = FakeServer::new(vec![FakeServer::sample()]);
    fake.quick_connect = false;
    let runner = setup_boot::runner(Arc::new(FakeNetwork::wired()), Arc::new(fake), dir.clone());
    let mut app = App::new();
    app.begin_setup(runner);
    wait(&mut app, "user name", |a| {
        matches!(a.setup_screen(), Some(Screen::UserName { .. }))
    });
    app.type_text("ada");
    for _ in 0..5 {
        app.press(Key::Down);
    }
    for _ in 0..4 {
        app.press(Key::Right);
    }
    app.press(Key::Select);
    assert!(matches!(app.setup_screen(), Some(Screen::Password { .. })));
    app.type_text("pw");
    for _ in 0..5 {
        app.press(Key::Down);
    }
    for _ in 0..4 {
        app.press(Key::Right);
    }
    app.press(Key::Select);
    wait(&mut app, "home", |a| !a.in_setup());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn quick_connect_against_a_real_jellyfin_saves_the_server_and_token() {
    let (Some(url), Some(user), Some(pw)) = (
        env("TVBENCH_JELLYFIN_URL"),
        env("TVBENCH_JELLYFIN_USER"),
        env("TVBENCH_JELLYFIN_PASSWORD"),
    ) else {
        eprintln!("skipped: no Jellyfin test server configured");
        return;
    };
    let dead = "127.0.0.1:9".parse().unwrap();
    let api = Arc::new(JellyfinSetup::with_broadcast(
        "tvbench-test-app-setup",
        dead,
    ));
    let owner = api.login(&url, &user, &pw).unwrap();
    let dir = temp("real");
    let runner = setup_boot::runner(Arc::new(FakeNetwork::wired()), api, dir.clone());
    let mut app = App::new();
    app.begin_setup(runner);
    wait(&mut app, "no server found", |a| {
        matches!(a.setup_screen(), Some(Screen::NoServers { .. }))
    });
    app.press(Key::Down);
    app.press(Key::Select);
    app.type_text(&url.replace("http://", ""));
    for _ in 0..5 {
        app.press(Key::Down);
    }
    for _ in 0..4 {
        app.press(Key::Right);
    }
    app.press(Key::Select);
    wait(&mut app, "code", |a| {
        matches!(
            a.setup_screen(),
            Some(Screen::QuickConnect { code: Some(_), .. })
        )
    });
    let Some(Screen::QuickConnect {
        code: Some(code), ..
    }) = app.setup_screen()
    else {
        unreachable!()
    };
    let code = code.clone();
    ureq::post(&format!("{url}/QuickConnect/Authorize"))
        .query("code", &code)
        .header(
            "Authorization",
            &format!(
                "MediaBrowser Client=\"t\", Device=\"t\", DeviceId=\"approver\", Version=\"1\", Token=\"{}\"",
                owner.token
            ),
        )
        .send_empty()
        .unwrap();
    wait(&mut app, "done", |a| {
        matches!(a.setup_screen(), Some(Screen::Done { .. })) || !a.in_setup()
    });
    let toml = std::fs::read_to_string(dir.join("providers.toml")).unwrap();
    assert!(toml.contains(&url));
    assert!(!toml.contains(&owner.token));
    let creds = std::fs::read_to_string(dir.join("credentials.json")).unwrap();
    let creds: std::collections::HashMap<String, String> = serde_json::from_str(&creds).unwrap();
    let (user_id, token) = creds["jellyfin"].split_once(':').unwrap();
    assert_eq!(user_id, owner.user_id);
    assert!(!token.is_empty());
    assert_ne!(token, owner.token);
    let provider = tv_providers::jellyfin::Jellyfin::new("jf", "t", &url, "tvbench-test-saved")
        .with_token(token, user_id);
    assert!(
        pollster::block_on(
            tv_core::provider::Provider::browse(&provider)
                .unwrap()
                .sections(&tv_core::provider::Ctx::default())
        )
        .is_ok()
    );
    let _ = std::fs::remove_dir_all(dir);
}
