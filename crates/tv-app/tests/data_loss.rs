use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tv_app::app::App;
use tv_app::setup_boot;
use tv_core::focus::Key;
use tv_core::setup::Screen;
use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs};
use tv_core::sources::Found;
use tv_core::sources::editor::{Row, Stage};

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-loss-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn wait(app: &mut App, what: &str, f: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !f(app) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "timed out: {what}"
        );
        app.step(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn focus_row(a: &mut App, target: usize) {
    for _ in 0..100 {
        let now = a.focused().unwrap().0;
        if now == target {
            return;
        }
        a.press(if now < target { Key::Down } else { Key::Up });
    }
    panic!("could not reach settings row {target}");
}

fn goto(a: &mut App, row: Row) {
    for _ in 0..60 {
        let ed = a.sources_editor().unwrap();
        let at = ed.rows().iter().position(|r| r.row == row).unwrap();
        let now = ed.selected();
        if at == now {
            return;
        }
        a.press(if at > now { Key::Down } else { Key::Up });
    }
    panic!("could not reach {row:?}");
}

fn finish_first_run_setup(dir: &Path) -> App {
    tv_app::config::override_config_dir_on_this_thread(Some(dir.to_path_buf()));
    assert!(tv_app::setup_boot::needed());
    let mut app = App::new();
    let jelly =
        FakeBackend::new().with_found(vec![fake_found("Living room", "http://192.168.1.20:8096")]);
    let conns = fake_connectors(
        Arc::new(jelly),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = setup_boot::runner(
        Arc::new(FakeNetwork::wired()),
        conns.clone(),
        dir.to_path_buf(),
    );
    let factory = setup_boot::factory(fake_specs(), conns, dir.to_path_buf());
    app.begin_setup(runner, factory);
    assert!(app.in_setup());
    wait(&mut app, "detected", |a| {
        matches!(a.setup_screen(), Some(Screen::Sources))
            && a.setup_editor().is_some_and(|e| e.detected().len() == 1)
    });
    app.press(Key::Left);
    app.press(Key::Select);
    wait(&mut app, "add another", |a| {
        matches!(a.setup_screen(), Some(Screen::AddAnother { .. }))
    });
    app.press(Key::Down);
    app.press(Key::Select);
    wait(&mut app, "home", |a| !a.in_setup());
    app
}

fn add_detected_dlna(a: &mut App) {
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    let add_row = a.settings_provider_rows() - 1;
    focus_row(a, add_row);
    a.press(Key::Select);
    assert!(a.in_sources());
    let found = Found {
        label: "NAS".into(),
        detail: "192.168.1.30".into(),
        values: [("url".to_string(), "http://127.0.0.1:1/desc.xml".to_string())]
            .into_iter()
            .collect(),
    };
    a.sources_editor_mut()
        .unwrap()
        .offer_detected("dlna", vec![found]);
    let ed = a.sources_editor().unwrap();
    assert_eq!(ed.detected().len(), 1);
    a.press(Key::Left);
    a.press(Key::Select);
    a.wait_sources_idle();
    assert!(matches!(a.sources_stage(), Some(Stage::Form { .. })));
    goto(a, Row::Save);
    a.press(Key::Select);
    a.settle(0.3);
    assert!(!a.in_sources());
}

fn provider_ids(dir: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(dir.join("providers.toml")).unwrap();
    tv_core::registry::Config::parse(&text)
        .unwrap()
        .providers
        .into_iter()
        .map(|p| p.id)
        .collect()
}

#[test]
fn adding_a_detected_dlna_after_first_run_setup_keeps_the_existing_jellyfin() {
    let dir = temp("journey");
    let mut app = finish_first_run_setup(&dir);
    let before = provider_ids(&dir);
    assert_eq!(before, vec!["living-room".to_string()]);
    add_detected_dlna(&mut app);

    let live: Vec<String> = app
        .env
        .data
        .registry
        .configured()
        .iter()
        .map(|e| e.id.clone())
        .collect();
    assert_eq!(live.len(), 2, "live registry: {live:?}");
    assert_eq!(live[0], "living-room", "live registry: {live:?}");

    let ids = provider_ids(&dir);
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_eq!(ids[0], "living-room");
    assert!(ids[1].starts_with("dlna"), "{ids:?}");
    assert_eq!(live, ids);
    let creds = std::fs::read_to_string(dir.join("credentials.json")).unwrap();
    assert!(creds.contains("token-1"));

    let mut again = App::from_config();
    again.wait_loaded();
    let live: Vec<String> = again
        .env
        .data
        .registry
        .configured()
        .iter()
        .map(|e| e.id.clone())
        .collect();
    assert_eq!(live, ids);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_corrupt_providers_file_shows_no_demo_is_not_overwritten_and_the_toast_names_the_bak() {
    let dir = temp("corrupt");
    let broken = "[[provider]\nid=";
    std::fs::write(dir.join("providers.toml"), broken).unwrap();
    std::fs::write(dir.join(tv_core::setup::store::MARKER), "1\n").unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(dir.clone()));
    let mut app = App::from_config();
    app.wait_loaded();
    let live: Vec<String> = app
        .env
        .data
        .registry
        .configured()
        .iter()
        .map(|e| e.id.clone())
        .collect();
    assert!(live.is_empty(), "{live:?}");
    let toast = app.toast_text().unwrap_or_default().to_string();
    assert!(toast.contains("providers.toml.bak"), "{toast}");
    assert_eq!(
        std::fs::read_to_string(dir.join("providers.toml")).unwrap(),
        broken
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_missing_providers_file_after_setup_is_an_empty_library_not_the_demo() {
    let dir = temp("missing");
    std::fs::write(dir.join(tv_core::setup::store::MARKER), "1\n").unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(dir.clone()));
    let mut app = App::from_config();
    app.wait_loaded();
    assert!(app.env.data.registry.configured().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_detected_dlna_added_beside_jellyfin_and_emby_keeps_all_three() {
    let dir = temp("three");
    std::fs::write(
        dir.join("providers.toml"),
        "[[provider]]\nid = \"jf\"\ntype = \"jellyfin\"\nname = \"Jelly\"\nurl = \"http://127.0.0.1:1\"\ncredentials = \"jf\"\n\n[[provider]]\nid = \"em\"\ntype = \"emby\"\nname = \"Emby\"\nurl = \"http://127.0.0.1:2\"\ncredentials = \"em\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("credentials.json"),
        "{\"jf\":\"a:one\",\"em\":\"b:two\"}",
    )
    .unwrap();
    std::fs::write(dir.join(tv_core::setup::store::MARKER), "1\n").unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(dir.clone()));
    let mut app = App::from_config();
    app.wait_loaded();
    add_detected_dlna(&mut app);
    let ids = provider_ids(&dir);
    assert_eq!(ids.len(), 3, "{ids:?}");
    assert_eq!(&ids[..2], &["jf".to_string(), "em".to_string()]);
    let creds = std::fs::read_to_string(dir.join("credentials.json")).unwrap();
    assert!(creds.contains("a:one") && creds.contains("b:two"));
    let bak = std::fs::read_to_string(dir.join("providers.toml.bak")).unwrap();
    assert!(bak.contains("emby") && !bak.contains("dlna"));
    let _ = std::fs::remove_dir_all(dir);
}
