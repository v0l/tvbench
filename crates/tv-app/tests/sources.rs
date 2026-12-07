use std::sync::Arc;

use tv_app::app::App;
use tv_core::focus::Key;
use tv_core::registry::{Config, MemoryCredentials};
use tv_core::sources::Book;
use tv_core::sources::editor::{Row, Stage};

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-appsrc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn media_folder(dir: &std::path::Path) -> std::path::PathBuf {
    let media = dir.join("media");
    std::fs::create_dir_all(media.join("Sample Movie (2020)")).unwrap();
    std::fs::write(
        media.join("Sample Movie (2020)/Sample Movie (2020).mkv"),
        b"x",
    )
    .unwrap();
    media
}

fn app_with_book(dir: &std::path::Path) -> App {
    let mut a = App::stress();
    a.book = Book::on_disk(dir.to_path_buf(), Arc::new(MemoryCredentials::default()));
    a.wait_loaded();
    a.open_tab(5);
    a.settle(0.3);
    a
}

fn down(a: &mut App, n: usize) {
    for _ in 0..n {
        a.press(Key::Down);
        a.settle(0.02);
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
}

fn editor_row(a: &mut App, row: Row) {
    let ed = a.sources_editor().unwrap();
    let at = ed.rows().iter().position(|r| r.row == row).unwrap();
    let now = ed.selected();
    for _ in 0..at.abs_diff(now) {
        a.press(if at > now { Key::Down } else { Key::Up });
    }
}

fn add_folder_source(a: &mut App, name: &str, path: &std::path::Path) {
    let add_row = a.settings_provider_rows() - 1;
    focus_row(a, add_row);
    a.press(Key::Select);
    assert!(a.in_sources());
    for _ in 0..2 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    assert!(matches!(a.sources_stage(), Some(Stage::Form { .. })));
    let ed = a.sources_editor_mut().unwrap();
    ed.values.insert("name".into(), name.into());
    ed.values
        .insert("path".into(), path.to_string_lossy().into());
    editor_row(a, Row::Save);
    a.press(Key::Select);
    a.settle(0.3);
}

#[test]
fn the_add_flow_lists_every_type_with_a_description_and_an_icon() {
    let dir = temp("types");
    let mut a = app_with_book(&dir);
    let add_row = a.settings_provider_rows() - 1;
    focus_row(&mut a, add_row);
    a.press(Key::Select);
    let ed = a.sources_editor().unwrap();
    let kinds: Vec<&str> = ed.types().iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            "jellyfin",
            "emby",
            "local_folder",
            "radio",
            "dlna",
            "remote"
        ]
    );
    for t in ed.types() {
        assert!(!t.description.is_empty() && !t.icon.is_empty());
    }
    a.press(Key::Back);
    a.settle(0.1);
    assert!(!a.in_sources());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn add_edit_disable_move_and_remove_go_through_the_toml_and_reload_home() {
    let dir = temp("round");
    let media = media_folder(&dir);
    let mut a = app_with_book(&dir);
    let rows_before = a.settings_provider_rows();
    assert_eq!(rows_before, 2);
    add_folder_source(&mut a, "Films", &media);
    assert!(!a.in_sources());
    assert_eq!(a.settings_provider_rows(), 2);
    let toml = std::fs::read_to_string(dir.join("providers.toml")).unwrap();
    assert!(toml.contains("type = \"local_folder\""), "{toml}");
    assert!(toml.contains("name = \"Films\""));
    assert!(Config::parse(&toml).is_ok());
    a.wait_loaded();
    assert!(a.env.data.registry.get("films").is_some());

    let at = a
        .env
        .data
        .registry
        .configured()
        .iter()
        .position(|e| e.id == "films")
        .unwrap();
    focus_row(&mut a, at);
    a.press(Key::Right);
    a.press(Key::Right);
    a.press(Key::Select);
    a.settle(0.3);
    let toml = std::fs::read_to_string(dir.join("providers.toml")).unwrap();
    assert!(toml.contains("enabled = false"), "{toml}");
    assert!(a.env.data.registry.get("films").is_none());
    assert_eq!(a.settings_provider_rows(), 2);

    focus_row(&mut a, at);
    a.press(Key::Select);
    assert!(a.in_sources());
    {
        let ed = a.sources_editor_mut().unwrap();
        ed.values.insert("name".into(), "Movies at home".into());
        ed.values.insert("enabled".into(), "true".into());
    }
    editor_row(&mut a, Row::Save);
    a.press(Key::Select);
    a.settle(0.3);
    let toml = std::fs::read_to_string(dir.join("providers.toml")).unwrap();
    assert!(toml.contains("Movies at home"), "{toml}");
    assert!(a.env.data.registry.get("films").is_some());

    focus_row(&mut a, at);
    for _ in 0..4 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    assert!(
        a.env
            .data
            .registry
            .configured()
            .iter()
            .any(|e| e.id == "films")
    );
    a.press(Key::Select);
    a.settle(0.3);
    assert_eq!(a.settings_provider_rows(), 1);
    let toml = std::fs::read_to_string(dir.join("providers.toml")).unwrap();
    assert!(!toml.contains("films"), "{toml}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_test_button_opens_the_form_and_shows_a_result_for_a_folder() {
    let dir = temp("test");
    let media = media_folder(&dir);
    let mut a = app_with_book(&dir);
    add_folder_source(&mut a, "Films", &media);
    let at = a
        .env
        .data
        .registry
        .configured()
        .iter()
        .position(|e| e.id == "films")
        .unwrap();
    focus_row(&mut a, at);
    a.press(Key::Right);
    a.press(Key::Select);
    assert!(a.in_sources());
    for _ in 0..200 {
        a.settle(0.05);
        std::thread::sleep(std::time::Duration::from_millis(5));
        if matches!(
            a.sources_editor().unwrap().test,
            tv_core::sources::editor::TestState::Passed(_)
        ) {
            break;
        }
    }
    match &a.sources_editor().unwrap().test {
        tv_core::sources::editor::TestState::Passed(r) => {
            assert!(r.lines[0].starts_with("Reached"), "{:?}", r.lines)
        }
        other => panic!("{other:?}"),
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_malformed_providers_file_is_kept_and_the_error_is_shown() {
    let dir = temp("broken");
    std::fs::write(dir.join("providers.toml"), "[[provider]\nid=").unwrap();
    let media = media_folder(&dir);
    let mut a = app_with_book(&dir);
    add_folder_source(&mut a, "Films", &media);
    assert!(a.in_sources());
    let ed = a.sources_editor().unwrap();
    assert!(
        ed.notice
            .as_deref()
            .unwrap_or("")
            .contains("providers.toml.bak")
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("providers.toml")).unwrap(),
        "[[provider]\nid="
    );
    let _ = std::fs::remove_dir_all(dir);
}
