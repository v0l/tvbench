mod fake;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use glass_bench_core::focus::Key;
use tv_app::app::App;
#[cfg(unix)]
use tv_core::registry::Config;
use tv_core::registry::{CredentialStore, MemoryCredentials};
use tv_core::sources::Book;
use tv_core::sources::editor::{Row, Stage, TestState};

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-journey-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn app_in(dir: &Path) -> (App, Arc<MemoryCredentials>) {
    let creds = Arc::new(MemoryCredentials::default());
    let mut a = App::stress();
    a.book = Book::on_disk(dir.to_path_buf(), creds.clone());
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    (a, creds)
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
        let at = ed.rows().iter().position(|r| r.row == row);
        let at = at.unwrap_or_else(|| panic!("row {row:?} not in the form"));
        let now = ed.selected();
        if at == now {
            return;
        }
        a.press(if at > now { Key::Down } else { Key::Up });
    }
    panic!("could not reach {row:?}");
}

fn press_row(a: &mut App, row: Row) {
    goto(a, row);
    a.press(Key::Select);
    a.wait_sources_idle();
}

fn type_over(a: &mut App, text: &str) {
    a.sources_editor_mut()
        .unwrap()
        .handle(tv_core::sources::editor::Event::Edit(
            glass_bench_core::text_field::Edit::SelectAll,
        ));
    a.type_text(text);
    a.sources_submit();
}

fn sign_in(a: &mut App, user: &str, password: &str) {
    press_row(a, Row::SignIn);
    type_over(a, user);
    type_over(a, password);
    a.wait_sources_idle();
}

fn fill(a: &mut App, field: &'static str, text: &str) {
    goto(a, Row::Field(field));
    a.press(Key::Select);
    assert!(matches!(a.sources_stage(), Some(Stage::Keyboard { .. })));
    a.sources_editor_mut()
        .unwrap()
        .handle(tv_core::sources::editor::Event::Edit(
            glass_bench_core::text_field::Edit::SelectAll,
        ));
    a.type_text(text);
    a.sources_submit();
    assert!(
        matches!(a.sources_stage(), Some(Stage::Form { .. })),
        "{field}: {:?}",
        a.sources_stage()
    );
}

#[test]
fn a_touch_tap_on_add_source_opens_the_type_picker() {
    use glass_bench_core::input::{Event, TouchPhase};
    let dir = temp("touch-add");
    let (mut a, _creds) = app_in(&dir);
    let mut st =
        tv_app::stage::Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap()))
            .unwrap();
    a.press(Key::Down);
    for _ in 0..30 {
        a.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(&mut st, 1920.0, 1080.0);
        a.step(1.0 / 60.0);
    }
    let add_row = a.settings_provider_rows() - 1;
    let at = a.slot_center(add_row, 0).expect("add source on screen");
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        a.input(Event::Touch { id: 1, phase, at });
    }
    assert!(a.in_sources());
    let _ = std::fs::remove_dir_all(dir);
}

fn start_add(a: &mut App, kind: &str) {
    let add_row = a.settings_provider_rows() - 1;
    focus_row(a, add_row);
    a.press(Key::Select);
    assert!(a.in_sources());
    let ed = a.sources_editor().unwrap();
    let t = ed.types().iter().position(|t| t.kind == kind).unwrap();
    let at = ed
        .pick_items()
        .iter()
        .position(|i| *i == tv_core::sources::editor::PickItem::Type(t))
        .unwrap();
    for _ in 0..at {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    assert!(matches!(a.sources_stage(), Some(Stage::Form { .. })));
}

fn save(a: &mut App) {
    press_row(a, Row::Save);
    a.settle(0.3);
    assert!(
        !a.in_sources(),
        "{:?}",
        a.sources_editor().map(|e| &e.errors)
    );
}

fn test_passes(a: &mut App) -> Vec<String> {
    press_row(a, Row::Test);
    match &a.sources_editor().unwrap().test {
        TestState::Passed(r) => r.lines.clone(),
        other => panic!("{other:?}"),
    }
}

fn home_titles(a: &mut App) -> Vec<String> {
    a.open_home();
    a.home_row_titles()
}

fn has_title(titles: &[String], start: &str) -> bool {
    titles.iter().any(|t| t.starts_with(start))
}

fn settings_buttons(a: &mut App, id: &str, col: usize) {
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    press_button(a, id, col);
}

fn press_button(a: &mut App, id: &str, col: usize) {
    let at = a
        .env
        .data
        .registry
        .configured()
        .iter()
        .position(|e| e.id == id)
        .unwrap();
    focus_row(a, at);
    for _ in 0..4 {
        a.press(Key::Left);
    }
    for _ in 0..col {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    a.settle(0.3);
}

fn lifecycle(a: &mut App, dir: &Path, id: &str, title: &str) {
    assert!(has_title(&home_titles(a), title), "{title} after add");
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);

    settings_buttons(a, id, 0);
    assert!(a.in_sources());
    fill(a, "name", "Renamed source");
    save(a);
    let toml = tv_core::store::export_toml(dir, false).unwrap();
    assert!(toml.contains("Renamed source"), "{toml}");

    settings_buttons(a, id, 2);
    let toml = tv_core::store::export_toml(dir, false).unwrap();
    assert!(toml.contains("enabled = false"), "{toml}");
    assert!(a.env.data.registry.get(id).is_none());
    assert!(!has_title(&home_titles(a), title), "{title} after disable");

    settings_buttons(a, id, 2);
    assert!(a.env.data.registry.get(id).is_some());
    assert!(has_title(&home_titles(a), title), "{title} after enable");

    settings_buttons(a, id, 4);
    assert!(
        a.env.data.registry.get(id).is_some(),
        "first press only asks"
    );
    press_button(a, id, 4);
    assert!(a.env.data.registry.get(id).is_none());
    let toml = tv_core::store::export_toml(dir, false).unwrap();
    assert!(!toml.contains(&format!("id = \"{id}\"")), "{toml}");
    assert!(!has_title(&home_titles(a), title), "{title} after remove");
}

#[test]
fn jellyfin_password_sign_in_shows_the_account_and_library_toggles_and_hides_a_library() {
    let server = fake::jellyfin();
    let dir = temp("jf");
    let (mut a, creds) = app_in(&dir);
    start_add(&mut a, "jellyfin");
    fill(&mut a, "url", &server.base);
    assert!(
        test_passes(&mut a)[0].contains("Fake Jellyfin"),
        "reached the server"
    );
    sign_in(&mut a, "ada", "bad");
    assert!(matches!(a.sources_stage(), Some(Stage::Form { .. })));
    assert!(a.sources_editor().unwrap().signed_in.is_none());
    sign_in(&mut a, "ada", "good");
    assert_eq!(
        a.sources_editor().unwrap().signed_in.as_deref(),
        Some("ada"),
        "{:?} {:?}",
        a.sources_editor().unwrap().notice,
        a.sources_stage()
    );
    let ed = a.sources_editor().unwrap();
    let rows = ed.rows();
    let account = rows.iter().find(|r| r.row == Row::Account).unwrap();
    assert_eq!(account.value, "ada");
    assert!(rows.iter().any(|r| r.row == Row::Library(0)));
    assert!(rows.iter().any(|r| r.row == Row::Library(1)));
    assert_eq!(
        rows.iter()
            .find(|r| r.row == Row::Library(0))
            .unwrap()
            .value,
        "Shown"
    );
    press_row(&mut a, Row::Library(0));
    let rows = a.sources_editor().unwrap().rows();
    assert_eq!(
        rows.iter()
            .find(|r| r.row == Row::Library(0))
            .unwrap()
            .value,
        "Hidden"
    );
    fill(&mut a, "name", "Den");
    save(&mut a);
    let toml = tv_core::store::export_toml(&dir, false).unwrap();
    assert!(toml.contains("hidden_libraries = \"Movies\""), "{toml}");
    assert!(toml.contains("user = \"ada\""), "{toml}");
    assert!(!toml.contains("good") && !toml.contains("tok"));
    assert_eq!(creds.get("den").as_deref(), Some("u1:tok"));
    let titles = home_titles(&mut a);
    assert!(has_title(&titles, "Shows"), "{titles:?}");
    assert!(!has_title(&titles, "Movies"), "{titles:?}");
    lifecycle(&mut a, &dir, "den", "Shows");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn jellyfin_quick_connect_signs_in_after_a_poll_and_sign_out_clears_it() {
    let server = fake::jellyfin();
    let dir = temp("jfqc");
    let (mut a, creds) = app_in(&dir);
    start_add(&mut a, "jellyfin");
    fill(&mut a, "url", &server.base);
    press_row(&mut a, Row::QuickConnect);
    match a.sources_stage() {
        Some(Stage::QuickConnect { code, .. }) => assert_eq!(code.as_deref(), Some("123456")),
        other => panic!("{other:?}"),
    }
    for _ in 0..3 {
        a.step(1.5);
        a.wait_sources_idle();
        if matches!(a.sources_stage(), Some(Stage::Form { .. })) {
            break;
        }
    }
    assert_eq!(
        a.sources_editor().unwrap().signed_in.as_deref(),
        Some("grace")
    );
    fill(&mut a, "name", "Study");
    save(&mut a);
    assert_eq!(creds.get("study").as_deref(), Some("u2:tok2"));
    settings_buttons(&mut a, "study", 0);
    press_row(&mut a, Row::SignOut);
    assert!(a.sources_editor().unwrap().signed_in.is_none());
    assert_eq!(creds.get("study"), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_local_folder_is_picked_with_the_app_list_and_its_rows_come_and_go() {
    let dir = temp("folder");
    let media = dir.join("media/Sample Movie (2020)");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("Sample Movie (2020).mkv"), b"x").unwrap();
    let (mut a, _) = app_in(&dir);
    start_add(&mut a, "local_folder");
    fill(&mut a, "name", "Films");
    a.sources_editor_mut()
        .unwrap()
        .values
        .insert("path".into(), dir.to_string_lossy().to_string());
    goto(&mut a, Row::Field("path"));
    a.press(Key::Select);
    let Some(Stage::Folder { entries, .. }) = a.sources_stage() else {
        panic!("no picker");
    };
    let at = entries.iter().position(|e| e == "media").unwrap();
    for _ in 0..at + 3 {
        a.press(Key::Down);
    }
    a.press(Key::Select);
    assert!(
        matches!(a.sources_stage(), Some(Stage::Folder { path, .. }) if path.ends_with("media"))
    );
    a.press(Key::Up);
    a.press(Key::Up);
    a.press(Key::Up);
    a.press(Key::Select);
    assert!(matches!(a.sources_stage(), Some(Stage::Form { .. })));
    assert!(a.sources_editor().unwrap().values["path"].ends_with("media"));
    let lines = test_passes(&mut a);
    assert!(lines[0].starts_with("Reached"), "{lines:?}");
    press_row(&mut a, Row::Action("scan"));
    assert!(a.sources_editor().unwrap().notice.is_some());
    save(&mut a);
    lifecycle(&mut a, &dir, "films", "Movies");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn radio_adds_one_station_to_the_list_file_and_its_row_comes_and_goes() {
    let dir = temp("radio");
    let list = dir.join("stations.m3u");
    std::fs::write(
        &list,
        "#EXTM3U\n#EXTINF:-1 group-title=\"Jazz\",Night Jazz\nhttp://stream.test/jazz\n",
    )
    .unwrap();
    let (mut a, _) = app_in(&dir);
    start_add(&mut a, "radio");
    fill(&mut a, "name", "Radio");
    fill(&mut a, "path", &list.to_string_lossy());
    press_row(&mut a, Row::Action("add_station"));
    assert_eq!(
        a.sources_editor().unwrap().notice.as_deref(),
        Some("Enter a station name")
    );
    fill(&mut a, "station_name", "Folk Hour");
    fill(&mut a, "station_url", "https://stream.test/folk");
    press_row(&mut a, Row::Action("add_station"));
    assert_eq!(
        a.sources_editor().unwrap().notice.as_deref(),
        Some("Added Folk Hour")
    );
    let text = std::fs::read_to_string(&list).unwrap();
    assert!(
        text.contains("Folk Hour | https://stream.test/folk"),
        "{text}"
    );
    assert_eq!(a.sources_editor().unwrap().values["station_name"], "");
    assert!(test_passes(&mut a)[0].starts_with("Reached"));
    save(&mut a);
    let toml = tv_core::store::export_toml(&dir, false).unwrap();
    assert!(!toml.contains("station_"), "{toml}");
    lifecycle(&mut a, &dir, "radio", "Radio stations");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dlna_is_tested_and_added_against_a_loopback_device() {
    let server = fake::dlna();
    let dir = temp("dlna");
    let (mut a, _) = app_in(&dir);
    start_add(&mut a, "dlna");
    fill(&mut a, "name", "Attic");
    fill(&mut a, "url", &format!("{}/desc.xml", server.base));
    let lines = test_passes(&mut a);
    assert!(
        lines.iter().any(|l| l.contains("Attic Videos")),
        "{lines:?}"
    );
    save(&mut a);
    lifecycle(&mut a, &dir, "attic", "Attic Videos");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
fn find_demo(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .map(|p| p.join("tvbench-demo-provider"))
        .find(|p| p.is_file())
}

#[cfg(unix)]
fn profile_args(exe: &Path) -> Vec<String> {
    let named = exe
        .ancestors()
        .filter_map(|p| p.file_name()?.to_str())
        .find(|n| matches!(*n, "debug" | "release"));
    match named {
        Some("release") => vec!["--release".into()],
        Some("debug") => Vec::new(),
        _ if cfg!(debug_assertions) => Vec::new(),
        _ => vec!["--release".into()],
    }
}

#[cfg(unix)]
fn demo_provider() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    if let Some(bin) = find_demo(&exe) {
        return bin;
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut args = vec![
        "build".to_string(),
        "-p".into(),
        "tv-providers".into(),
        "--bin".into(),
        "tvbench-demo-provider".into(),
    ];
    args.extend(profile_args(&exe));
    let ok = std::process::Command::new(cargo)
        .args(&args)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    find_demo(&exe).expect("demo provider built")
}

#[cfg(unix)]
#[test]
fn demo_provider_builds_in_the_test_profile() {
    assert_eq!(
        profile_args(Path::new("/t/target/release/deps/tv-app-abcd")),
        vec!["--release"]
    );
    assert!(profile_args(Path::new("/t/target/debug/deps/tv-app-abcd")).is_empty());
    assert_eq!(
        profile_args(Path::new(
            "/t/target/release/build/tv-app/9a2c88f0/out/library-9a2c88f0"
        )),
        vec!["--release"]
    );
}

#[cfg(unix)]
#[test]
fn a_remote_program_is_added_tested_restarted_and_removed() {
    let bin = demo_provider();
    let dir = temp("remote");
    let (mut a, _) = app_in(&dir);
    start_add(&mut a, "remote");
    fill(&mut a, "name", "Tiny");
    goto(&mut a, Row::Field("path"));
    a.press(Key::Select);
    type_over(&mut a, "/no/such/program");
    match a.sources_stage() {
        Some(Stage::Keyboard { notice, .. }) => {
            assert_eq!(notice.as_deref(), Some("That file does not exist"))
        }
        other => panic!("{other:?}"),
    }
    type_over(&mut a, &bin.to_string_lossy());
    assert!(matches!(a.sources_stage(), Some(Stage::Form { .. })));
    let lines = test_passes(&mut a);
    assert!(lines[0].starts_with("Reached"), "{lines:?}");
    press_row(&mut a, Row::Action("restart"));
    let notice = a.sources_editor().unwrap().notice.clone().unwrap();
    assert!(notice.starts_with("Restarted"), "{notice}");
    save(&mut a);
    let toml = tv_core::store::export_toml(&dir, false).unwrap();
    assert!(toml.contains("type = \"remote\""), "{toml}");
    let titles = home_titles(&mut a);
    assert!(titles.len() > 3, "{titles:?}");
    settings_buttons(&mut a, "tiny", 4);
    press_button(&mut a, "tiny", 4);
    assert!(a.env.data.registry.get("tiny").is_none());
    let _ = Config::parse(&tv_core::store::export_toml(&dir, false).unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}
