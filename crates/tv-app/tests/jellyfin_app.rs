use std::sync::Arc;

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::data::{Data, base_registry};
use tv_core::registry::{Config, MemoryCredentials};

fn env(n: &str) -> Option<String> {
    std::env::var(n).ok().filter(|v| !v.is_empty())
}

#[test]
fn the_app_shows_a_real_jellyfin_server_after_login() {
    let (Some(url), Some(user), Some(pw)) = (
        env("TVBENCH_JELLYFIN_URL"),
        env("TVBENCH_JELLYFIN_USER"),
        env("TVBENCH_JELLYFIN_PASSWORD"),
    ) else {
        eprintln!("skipped: no Jellyfin test server configured");
        return;
    };
    let j = tv_providers::jellyfin::Jellyfin::new("jf", "Jellyfin test", &url, "tvbench-test-app");
    let s = j.login(&user, &pw).unwrap();
    let creds = MemoryCredentials::default();
    tv_core::registry::CredentialStore::set(&creds, "jf", &format!("{}:{}", s.user_id, s.token))
        .unwrap();
    let mut r = base_registry();
    let cfg = Config::parse(&format!(
        "[[provider]]\nid='jf'\ntype='jellyfin'\nname='Jellyfin test'\nurl='{url}'\ncredentials='jf'\n"
    ))
    .unwrap();
    assert!(r.build(&cfg, &creds).is_empty());
    let mut a = App::with_data(Data::new(r));
    a.wait_loaded();
    a.settle(0.5);
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    assert_eq!(a.details_open(), 1);
    a.wait_loaded();
    a.settle(1.0);
    let _ = Arc::new(0);
}
