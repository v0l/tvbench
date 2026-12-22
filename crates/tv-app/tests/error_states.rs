use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::data::{Data, base_registry};
use tv_core::registry::{Config, MemoryCredentials, Registry};

fn app_with(toml: &str) -> App {
    let mut r: Registry = base_registry();
    let cfg = Config::parse(toml).unwrap();
    let failures = r.build(&cfg, &MemoryCredentials::default());
    let mut d = Data::new(r);
    d.failures = failures;
    d.timeout = std::time::Duration::from_secs(2);
    App::with_data(d)
}

#[test]
fn an_unreachable_server_gives_an_empty_home_with_a_reason_not_a_crash() {
    let mut a = app_with(
        "[[provider]]\nid='jf'\ntype='jellyfin'\nname='Dead server'\nurl='http://127.0.0.1:1'\n",
    );
    a.wait_loaded();
    a.settle(0.5);
    assert_eq!(a.screen_name(), "home");
    assert!(a.home_is_empty());
    assert!(
        !a.home_problems().is_empty(),
        "the user is told what failed"
    );
    a.press(Key::Up);
    a.press(Key::Right);
    a.press(Key::Right);
    a.press(Key::Right);
    a.press(Key::Right);
    a.press(Key::Right);
    a.press(Key::Select);
    assert_eq!(a.screen_name(), "settings");
}

#[test]
fn no_sources_at_all_shows_the_add_a_source_state() {
    let mut a = app_with("");
    a.wait_loaded();
    a.settle(0.5);
    assert!(a.home_is_empty());
    assert!(a.home_problems().is_empty());
}

#[test]
fn an_unknown_provider_type_is_reported() {
    let mut a = app_with("[[provider]]\nid='x'\ntype='plex'\n");
    a.wait_loaded();
    assert!(a.home_is_empty());
    assert!(a.home_problems().iter().any(|p| p.contains("x")));
}
