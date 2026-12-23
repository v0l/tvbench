use std::sync::Arc;

use super::connect::{Account, Connector, Report};
use super::editor::{
    Editor, Effect, Event, Mode, Outcome, PickItem, Reply, Row, Stage, TestState, run_task,
};
use super::manage::Book;
use super::spec::*;
use crate::registry::{Config, CredentialStore, MemoryCredentials};
use crate::setup::{ApiError, QuickConnectState, Ticket};
use glass_bench_core::focus::Key;

fn server_spec() -> ConfigSpec {
    ConfigSpec::new("fake", "Fake server", "A test server", "server")
        .sign_in(&[SignIn::UserPassword, SignIn::QuickConnect])
        .discoverable()
        .with_libraries()
        .field(
            Field::new("url", "Server address", FieldKind::Url, Store::Url)
                .required()
                .port(8096)
                .help("Where the server listens"),
        )
        .field(
            Field::new("username", "User name", FieldKind::Text, Store::Transient)
                .help("Account name"),
        )
        .field(
            Field::new("password", "Password", FieldKind::Secret, Store::Transient)
                .help("Account password"),
        )
        .field(
            Field::new(
                "credential",
                "Saved sign in",
                FieldKind::Secret,
                Store::Credential,
            )
            .internal()
            .help("Kept in the credential store"),
        )
        .field(
            Field::option("quality", "Quality", FieldKind::Choice)
                .choices(&[("auto", "Auto"), ("low", "Low")])
                .default("auto")
                .help("Cap"),
        )
        .field(
            Field::option("hidden_libraries", "Hidden libraries", FieldKind::Text)
                .internal()
                .help("Libraries left off Home"),
        )
}

fn path_spec() -> ConfigSpec {
    ConfigSpec::new("list", "List", "A list file", "list").field(
        Field::new("path", "List file", FieldKind::Path, Store::Path)
            .required()
            .must_exist()
            .help("Where the list is"),
    )
}

fn folder_spec() -> ConfigSpec {
    ConfigSpec::new("folder", "Folder", "A folder", "folder")
        .field(
            Field::new("path", "Folder", FieldKind::Folder, Store::Path)
                .required()
                .must_exist()
                .help("Where the media is"),
        )
        .field(
            Field::option("recurse", "Include sub folders", FieldKind::Toggle)
                .default("true")
                .help("Scan below the folder"),
        )
}

struct Fake;

impl Connector for Fake {
    fn test(&self, values: &Values, credential: Option<&str>) -> Result<Report, String> {
        if values.get("url").map(String::as_str) == Some("http://down:8096") {
            return Err("Cannot reach the server".into());
        }
        Ok(Report {
            lines: vec!["Fake 1.0".into()],
            user: credential.map(|_| "ada".to_string()),
            signed_out: credential.is_none(),
        })
    }

    fn sign_in(&self, _v: &Values, user: &str, password: &str) -> Result<Account, ApiError> {
        if password == "good" {
            Ok(Account {
                user_name: user.into(),
                credential: "u1:tok".into(),
            })
        } else {
            Err(ApiError::Rejected("Wrong user name or password".into()))
        }
    }

    fn quick_connect_start(&self, _v: &Values) -> Result<Ticket, ApiError> {
        Ok(Ticket {
            code: "123456".into(),
            secret: "s".into(),
        })
    }

    fn quick_connect_poll(&self, _v: &Values, _s: &str) -> Result<QuickConnectState, ApiError> {
        Ok(QuickConnectState::Authorized)
    }

    fn quick_connect_finish(&self, _v: &Values, _s: &str) -> Result<Account, ApiError> {
        Ok(Account {
            user_name: "grace".into(),
            credential: "u2:tok2".into(),
        })
    }
}

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-src-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn connectors() -> Vec<(&'static str, Arc<dyn Connector>)> {
    vec![("fake", Arc::new(Fake) as Arc<dyn Connector>)]
}

fn run(ed: &mut Editor, effects: Vec<Effect>) {
    for e in effects {
        let c = ed.connector().unwrap();
        let reply = run_task(&*c, &e);
        let more = ed.handle(Event::Reply { id: e.id, reply });
        run(ed, more);
    }
}

fn press(ed: &mut Editor, k: Key) {
    let fx = ed.handle(Event::Key(k));
    run(ed, fx);
}

fn press_back(ed: &mut Editor) {
    let fx = ed.handle(Event::Back);
    run(ed, fx);
}

fn go_to(ed: &mut Editor, row: Row) {
    let at = ed.rows().iter().position(|r| r.row == row).unwrap();
    ed.handle(Event::Highlight(at));
}

fn type_into(ed: &mut Editor, field: &'static str, text: &str) {
    go_to(ed, Row::Field(field));
    press(ed, Key::Select);
    for c in text.chars() {
        ed.handle(Event::Text(c));
    }
    let fx = ed.handle(Event::Submit);
    run(ed, fx);
}

#[test]
fn every_spec_field_is_checked_for_label_help_and_secrets() {
    assert!(problems(&server_spec()).is_empty());
    assert!(problems(&folder_spec()).is_empty());
    let bad = ConfigSpec::new("bad", "Bad", "Bad", "x").field(Field::new(
        "k",
        "",
        FieldKind::Secret,
        Store::Option,
    ));
    let p = problems(&bad).join("\n");
    assert!(p.contains("label is empty"));
    assert!(p.contains("help is empty"));
    assert!(p.contains("secret field is written to providers.toml"));
}

#[test]
fn urls_get_a_scheme_and_a_port_and_bad_ones_are_refused() {
    let f = Field::new("url", "Address", FieldKind::Url, Store::Url)
        .required()
        .port(8096);
    assert_eq!(f.normalise("10.0.0.5").unwrap(), "http://10.0.0.5:8096");
    assert_eq!(f.normalise("https://a.b/x/").unwrap(), "https://a.b/x");
    assert!(f.normalise("").is_err());
    assert!(f.normalise("host:99999").is_err());
    assert!(f.normalise("host:").is_err());
    assert!(f.normalise("host:abc").is_err());
    assert!(f.normalise("ftp://x").is_err());
    assert!(f.normalise("a b").is_err());
}

#[test]
fn a_folder_that_does_not_exist_is_refused() {
    let f = folder_spec();
    let field = f.get("path").unwrap();
    assert!(field.normalise("/definitely/not/here").is_err());
    assert!(
        field
            .normalise(&std::env::temp_dir().to_string_lossy())
            .is_ok()
    );
}

#[test]
fn numbers_are_range_checked() {
    let f = Field::option("n", "N", FieldKind::Number).range(1, 10);
    assert_eq!(f.normalise("5").unwrap(), "5");
    assert!(f.normalise("0").is_err());
    assert!(f.normalise("11").is_err());
    assert!(f.normalise("x").is_err());
}

#[test]
fn add_edit_remove_round_trip_keeps_secrets_out_of_the_toml() {
    let dir = temp("round");
    let creds = Arc::new(MemoryCredentials::default());
    let mut book = Book::on_disk(dir.clone(), creds.clone());
    let spec = server_spec();
    let mut values = spec.defaults();
    values.insert("name".into(), "Den".into());
    values.insert("url".into(), "10.0.0.5".into());
    values.insert("credential".into(), "u:secret-token".into());
    values.insert("quality".into(), "low".into());
    let (_, id) = book.add(&spec, &values).unwrap();
    assert_eq!(id, "den");
    let text = exported(&dir);
    assert!(text.contains("quality = \"low\""));
    assert!(text.contains("url = \"http://10.0.0.5:8096\""));
    assert_eq!(creds.get("den").as_deref(), Some("u:secret-token"));
    let cfg = Config::parse(&text).unwrap();
    assert_eq!(cfg.providers[0].credentials.as_deref(), Some("den"));

    values.insert("name".into(), "Den 2".into());
    values.insert("credential".into(), String::new());
    values.insert("quality".into(), "auto".into());
    book.edit(&spec, "den", &values).unwrap();
    let cfg = book.config().unwrap();
    assert_eq!(cfg.providers[0].name.as_deref(), Some("Den 2"));
    assert!(cfg.providers[0].options.is_empty());
    assert_eq!(creds.get("den").as_deref(), Some("u:secret-token"));

    book.remove("den").unwrap();
    assert!(book.config().unwrap().providers.is_empty());
    assert_eq!(creds.get("den"), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn the_databases_and_the_directory_are_private_and_secrets_stay_out_of_the_export() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp("private");
    let creds = crate::store::credentials_at(&dir);
    let mut book = Book::on_disk(dir.clone(), creds);
    let spec = server_spec();
    let mut v = spec.defaults();
    v.insert("url".into(), "10.0.0.5".into());
    v.insert("credential".into(), "u:very-secret".into());
    book.add(&spec, &v).unwrap();
    let mode = |p: std::path::PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(dir.join("config.db")), 0o600);
    assert_eq!(mode(dir.clone()), 0o700);
    assert!(!exported(&dir).contains("very-secret"));
    assert!(
        crate::store::export_toml(&dir, true)
            .unwrap()
            .contains("very-secret")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_malformed_file_is_never_overwritten() {
    let dir = temp("bad");
    std::fs::create_dir_all(&dir).unwrap();
    let broken = "[[provider]\nid = ";
    std::fs::write(dir.join("providers.toml"), broken).unwrap();
    let mut book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    let mut v = folder_spec().defaults();
    v.insert("path".into(), std::env::temp_dir().to_string_lossy().into());
    let err = book.add(&folder_spec(), &v).unwrap_err();
    assert!(err.contains("providers.toml.bak"), "{err}");
    assert_eq!(
        std::fs::read_to_string(dir.join("providers.toml")).unwrap(),
        broken
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("providers.toml.bak")).unwrap(),
        broken
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ids_are_automatic_unique_and_sign_out_forgets_the_credential() {
    let creds = Arc::new(MemoryCredentials::default());
    let mut book = Book::in_memory(Config::default(), creds.clone());
    let spec = server_spec();
    let mut v = spec.defaults();
    v.insert("url".into(), "10.0.0.5".into());
    v.insert("credential".into(), "a:b".into());
    let (_, a) = book.add(&spec, &v).unwrap();
    let (_, b) = book.add(&spec, &v).unwrap();
    assert_eq!((a.as_str(), b.as_str()), ("fake-server", "fake-server-2"));
    book.sign_out(&a).unwrap();
    assert_eq!(creds.get(&a), None);
    assert!(creds.get(&b).is_some());
    book.set_enabled(&a, false).unwrap();
    book.move_up(&b).unwrap();
    let cfg = book.config().unwrap();
    assert_eq!(cfg.providers[0].id, b);
    assert!(!cfg.providers[1].enabled);
}

#[test]
fn the_form_validates_and_shows_messages_before_saving() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(server_spec(), connectors(), book);
    go_to(&mut ed, Row::Save);
    press(&mut ed, Key::Select);
    assert!(ed.outcome.is_none());
    assert!(ed.errors.iter().any(|(k, _)| k == "url"));
    let row = ed
        .rows()
        .into_iter()
        .find(|r| r.row == Row::Field("url"))
        .unwrap();
    assert!(row.error.is_some());
    type_into(&mut ed, "url", "10.0.0.5");
    go_to(&mut ed, Row::Save);
    press(&mut ed, Key::Select);
    assert!(matches!(ed.outcome, Some(Outcome::Saved { .. })));
}

#[test]
fn the_editor_keyboard_is_typed_by_moving_down_right_and_up_on_the_keys() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(server_spec(), connectors(), book);
    go_to(&mut ed, Row::Field("url"));
    press(&mut ed, Key::Select);
    for k in [
        Key::Down,
        Key::Right,
        Key::Right,
        Key::Select,
        Key::Up,
        Key::Select,
        Key::Up,
        Key::Select,
    ] {
        press(&mut ed, k);
    }
    assert_eq!(ed.keyboard().unwrap().text(), "de3");
}

#[test]
fn a_bad_value_typed_on_the_keyboard_stays_on_the_keyboard_with_a_notice() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(server_spec(), connectors(), book);
    type_into(&mut ed, "url", "host:99999");
    match &ed.stage {
        Stage::Keyboard { notice, .. } => assert!(notice.is_some()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn password_sign_in_stores_the_credential_and_never_the_password() {
    let creds = Arc::new(MemoryCredentials::default());
    let book = Book::in_memory(Config::default(), creds.clone());
    let mut ed = Editor::for_type(server_spec(), connectors(), book);
    type_into(&mut ed, "url", "10.0.0.5");
    go_to(&mut ed, Row::SignIn);
    press(&mut ed, Key::Select);
    for c in "ada".chars() {
        ed.handle(Event::Text(c));
    }
    let fx = ed.handle(Event::Submit);
    run(&mut ed, fx);
    for c in "good".chars() {
        ed.handle(Event::Text(c));
    }
    let fx = ed.handle(Event::Submit);
    run(&mut ed, fx);
    assert_eq!(ed.signed_in.as_deref(), Some("ada"));
    assert!(ed.rows().iter().any(|r| r.row == Row::SignOut));
    go_to(&mut ed, Row::Save);
    press(&mut ed, Key::Select);
    let Some(Outcome::Saved { id }) = ed.outcome.clone() else {
        panic!("not saved");
    };
    assert_eq!(creds.get(&id).as_deref(), Some("u1:tok"));
}

#[test]
fn a_wrong_password_returns_to_the_form_with_the_reason() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(server_spec(), connectors(), book);
    type_into(&mut ed, "url", "10.0.0.5");
    go_to(&mut ed, Row::SignIn);
    press(&mut ed, Key::Select);
    for c in "ada".chars() {
        ed.handle(Event::Text(c));
    }
    let fx = ed.handle(Event::Submit);
    run(&mut ed, fx);
    for c in "bad".chars() {
        ed.handle(Event::Text(c));
    }
    let fx = ed.handle(Event::Submit);
    run(&mut ed, fx);
    assert!(matches!(ed.stage, Stage::Form { .. }));
    assert_eq!(ed.notice.as_deref(), Some("Wrong user name or password"));
    assert!(ed.signed_in.is_none());
}

#[test]
fn quick_connect_shows_a_code_then_signs_in_after_a_poll() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(server_spec(), connectors(), book);
    type_into(&mut ed, "url", "10.0.0.5");
    go_to(&mut ed, Row::QuickConnect);
    press(&mut ed, Key::Select);
    match &ed.stage {
        Stage::QuickConnect { code, .. } => assert_eq!(code.as_deref(), Some("123456")),
        other => panic!("{other:?}"),
    }
    let fx = ed.handle(Event::Tick(1.0));
    assert!(fx.is_empty());
    let fx = ed.handle(Event::Tick(1.5));
    run(&mut ed, fx);
    assert_eq!(ed.signed_in.as_deref(), Some("grace"));
    assert!(matches!(ed.stage, Stage::Form { .. }));
}

#[test]
fn a_late_result_after_going_back_is_ignored() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(server_spec(), connectors(), book);
    type_into(&mut ed, "url", "10.0.0.5");
    go_to(&mut ed, Row::Test);
    let fx = ed.handle(Event::Key(Key::Select));
    assert_eq!(ed.test, TestState::Running);
    let stale = fx[0].id;
    let fx2 = {
        go_to(&mut ed, Row::Test);
        ed.handle(Event::Key(Key::Select))
    };
    ed.handle(Event::Reply {
        id: stale,
        reply: Reply::Tested(Err("old".into())),
    });
    assert_eq!(ed.test, TestState::Running);
    run(&mut ed, fx2);
    assert!(matches!(ed.test, TestState::Passed(_)));
}

#[test]
fn test_connection_reports_failure_and_success() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(server_spec(), connectors(), book);
    type_into(&mut ed, "url", "down");
    go_to(&mut ed, Row::Test);
    press(&mut ed, Key::Select);
    assert_eq!(ed.test, TestState::Failed("Cannot reach the server".into()));
    ed.values
        .insert("url".into(), "http://10.0.0.5:8096".into());
    go_to(&mut ed, Row::Test);
    press(&mut ed, Key::Select);
    assert!(matches!(&ed.test, TestState::Passed(r) if r.lines == vec!["Fake 1.0".to_string()]));
}

#[test]
fn the_picker_lists_the_types_and_leads_to_their_form() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::add(vec![server_spec(), folder_spec()], connectors(), book);
    assert!(ed.is_picking());
    assert_eq!(ed.types().len(), 2);
    assert_eq!(ed.types()[1].icon, "folder");
    assert_eq!(ed.pick_items()[0], PickItem::Address);
    press(&mut ed, Key::Right);
    press(&mut ed, Key::Right);
    press(&mut ed, Key::Select);
    assert_eq!(ed.spec.as_ref().unwrap().kind, "folder");
    press_back(&mut ed);
    assert!(ed.is_picking());
    press_back(&mut ed);
    assert_eq!(ed.outcome, Some(Outcome::Cancelled));
}

#[test]
fn reset_restores_defaults_but_keeps_the_address() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(server_spec(), connectors(), book);
    type_into(&mut ed, "url", "10.0.0.5");
    go_to(&mut ed, Row::Field("quality"));
    press(&mut ed, Key::Select);
    assert_eq!(ed.values["quality"], "low");
    go_to(&mut ed, Row::Reset);
    press(&mut ed, Key::Select);
    assert_eq!(ed.values["quality"], "auto");
    assert_eq!(ed.values["url"], "http://10.0.0.5:8096");
}

#[test]
fn edit_mode_hides_the_id_and_keeps_the_stored_secret_unshown() {
    let creds = Arc::new(MemoryCredentials::default());
    let mut book = Book::in_memory(Config::default(), creds.clone());
    let spec = server_spec();
    let mut v = spec.defaults();
    v.insert("url".into(), "10.0.0.5".into());
    v.insert("credential".into(), "u:t".into());
    let (cfg, id) = book.add(&spec, &v).unwrap();
    let entry = cfg.providers.iter().find(|p| p.id == id).unwrap();
    let mut ed = Editor::edit(vec![spec], connectors(), book, entry).unwrap();
    assert_eq!(ed.mode, Mode::Edit);
    assert!(ed.rows().iter().all(|r| r.row != Row::Field("id")));
    assert!(ed.rows().iter().any(|r| r.row == Row::SignOut));
    assert!(ed.rows().iter().all(|r| !r.value.contains("u:t")));
    go_to(&mut ed, Row::Test);
    press(&mut ed, Key::Select);
    assert!(matches!(&ed.test, TestState::Passed(r) if r.user.as_deref() == Some("ada")));
}

#[test]
fn a_path_longer_than_128_characters_is_typed_whole_and_accepted() {
    let root = temp("longpath");
    let mut deep = root.clone();
    while deep.to_string_lossy().chars().count() < 300 {
        deep = deep.join("a-folder-with-a-long-name");
    }
    std::fs::create_dir_all(&deep).unwrap();
    let file = deep.join("list.m3u");
    std::fs::write(&file, "name | http://a\n").unwrap();
    let path = file.to_string_lossy().to_string();
    assert!(
        path.chars().count() >= 300,
        "{} chars",
        path.chars().count()
    );
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(path_spec(), Vec::new(), book);
    type_into(&mut ed, "path", &path);
    assert!(matches!(ed.stage, Stage::Form { .. }), "{:?}", ed.stage);
    assert_eq!(ed.values["path"], path);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_folder_longer_than_128_characters_is_picked_whole() {
    let root = temp("longfolder");
    let mut deep = root.clone();
    while deep.to_string_lossy().chars().count() < 300 {
        deep = deep.join("a-folder-with-a-long-name");
    }
    std::fs::create_dir_all(&deep).unwrap();
    let path = deep.to_string_lossy().to_string();
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(folder_spec(), Vec::new(), book);
    ed.values.insert("path".into(), path.clone());
    go_to(&mut ed, Row::Field("path"));
    press(&mut ed, Key::Select);
    assert!(matches!(&ed.stage, Stage::Folder { path: at, .. } if at == &path));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn folders_are_picked_with_the_apps_own_list() {
    let root = temp("pick");
    std::fs::create_dir_all(root.join("films/sub")).unwrap();
    std::fs::create_dir_all(root.join("music")).unwrap();
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::for_type(folder_spec(), Vec::new(), book);
    ed.values
        .insert("path".into(), root.to_string_lossy().into());
    go_to(&mut ed, Row::Field("path"));
    press(&mut ed, Key::Select);
    let Stage::Folder { entries, path, .. } = &ed.stage else {
        panic!("not a folder list");
    };
    assert_eq!(entries, &vec!["films".to_string(), "music".to_string()]);
    assert_eq!(path, &root.to_string_lossy().to_string());
    ed.handle(Event::Highlight(3));
    press(&mut ed, Key::Select);
    ed.handle(Event::Highlight(0));
    press(&mut ed, Key::Select);
    assert_eq!(
        ed.values["path"],
        root.join("films").to_string_lossy().to_string()
    );
    assert!(matches!(ed.stage, Stage::Form { .. }));
    let _ = std::fs::remove_dir_all(root);
}

fn add_folder(book: &mut Book, name: &str) -> String {
    let mut v = folder_spec().defaults();
    v.insert("name".into(), name.into());
    v.insert("path".into(), std::env::temp_dir().to_string_lossy().into());
    book.add(&folder_spec(), &v).unwrap().1
}

fn ids_on_disk(dir: &std::path::Path) -> Vec<String> {
    crate::store::config_store(dir)
        .unwrap()
        .providers()
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect()
}

fn exported(dir: &std::path::Path) -> String {
    crate::store::export_toml(dir, false).unwrap()
}

#[test]
fn a_write_that_drops_a_source_is_refused_and_writes_nothing() {
    let dir = temp("shrink");
    let mut book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    let a = add_folder(&mut book, "One");
    let b = add_folder(&mut book, "Two");
    let before = exported(&dir);
    let mut shrunk = book.config().unwrap();
    shrunk.providers.retain(|p| p.id != a);
    let err = book.replace_all(shrunk).unwrap_err();
    assert!(err.contains(&a), "{err}");
    assert_eq!(exported(&dir), before);
    assert_eq!(ids_on_disk(&dir), vec![a, b]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn allow_transcode_is_stored_per_source_on_disk_and_keeps_every_source() {
    let dir = temp("allow-transcode");
    let mut book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    let a = add_folder(&mut book, "One");
    let b = add_folder(&mut book, "Two");
    let option = |book: &Book, id: &str| {
        book.config()
            .unwrap()
            .providers
            .into_iter()
            .find(|p| p.id == id)
            .unwrap()
            .options
            .get("allow_transcode")
            .cloned()
    };
    assert_eq!(option(&book, &a), None);
    book.set_option(&a, "allow_transcode", "true").unwrap();
    assert_eq!(option(&book, &a).as_deref(), Some("true"));
    assert_eq!(option(&book, &b), None);
    assert_eq!(ids_on_disk(&dir), vec![a, b]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_in_memory_book_refuses_a_shrinking_write_too() {
    let mut book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let a = add_folder(&mut book, "One");
    add_folder(&mut book, "Two");
    let mut shrunk = book.config().unwrap();
    shrunk.providers.retain(|p| p.id != a);
    assert!(book.replace_all(shrunk).is_err());
    assert_eq!(book.config().unwrap().providers.len(), 2);
}

#[test]
fn remove_edit_and_move_still_write() {
    let dir = temp("mutate");
    let mut book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    let a = add_folder(&mut book, "One");
    let b = add_folder(&mut book, "Two");
    let c = add_folder(&mut book, "Three");
    book.move_up(&c).unwrap();
    assert_eq!(ids_on_disk(&dir), vec![a.clone(), c.clone(), b.clone()]);
    let mut v = folder_spec().defaults();
    v.insert("name".into(), "Renamed".into());
    v.insert("path".into(), std::env::temp_dir().to_string_lossy().into());
    book.edit(&folder_spec(), &b, &v).unwrap();
    assert_eq!(ids_on_disk(&dir).len(), 3);
    book.remove(&a).unwrap();
    assert_eq!(ids_on_disk(&dir), vec![c, b]);
    let _ = std::fs::remove_dir_all(dir);
}

struct Prober;

impl Connector for Prober {
    fn test(&self, _v: &Values, _c: Option<&str>) -> Result<Report, String> {
        Ok(Report::default())
    }

    fn probe(&self, host: &str) -> Result<super::connect::Sweep, String> {
        let mut values = Values::new();
        values.insert("url".into(), format!("http://{host}:8096"));
        let found = if host == "nas" {
            vec![super::connect::Found {
                label: "Nas server".into(),
                detail: format!("http://{host}:8096"),
                values,
            }]
        } else {
            Vec::new()
        };
        Ok(super::connect::Sweep {
            found,
            rejected: vec!["port 8096 closed".into()],
            ..Default::default()
        })
    }
}

fn run_probe(ed: &mut Editor, fx: Vec<Effect>) {
    for e in fx {
        let reply = run_task(&Prober, &e);
        ed.handle(Event::Reply { id: e.id, reply });
    }
}

fn address(ed: &mut Editor, host: &str) {
    let at = ed
        .pick_items()
        .iter()
        .position(|i| *i == PickItem::Address)
        .unwrap();
    ed.handle(Event::Highlight(at));
    ed.handle(Event::Key(Key::Select));
    assert!(matches!(ed.stage, Stage::Keyboard { key: "address", .. }));
    for c in host.chars() {
        ed.handle(Event::Text(c));
    }
    let fx = ed.handle(Event::Submit);
    assert_eq!(fx.len(), 1, "one probe per kind that can be found");
    assert!(ed.is_waiting());
    run_probe(ed, fx);
}

#[test]
fn the_address_card_probes_and_puts_what_answered_first_on_the_pick_screen() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::add(vec![server_spec(), folder_spec()], connectors(), book);
    address(&mut ed, "nas");
    assert!(ed.is_picking());
    assert!(!ed.is_waiting());
    assert_eq!(ed.detected().len(), 1);
    assert_eq!(ed.pick_items()[ed.selected()], PickItem::Detected(0));
    assert!(ed.rows().is_empty(), "no form yet, so no address rows");
}

#[test]
fn an_address_where_nothing_answers_stays_on_the_pick_screen_with_the_reason() {
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    let mut ed = Editor::add(vec![server_spec(), folder_spec()], connectors(), book);
    address(&mut ed, "printer");
    assert!(ed.is_picking());
    assert!(ed.detected().is_empty());
    assert_eq!(ed.pick_items()[ed.selected()], PickItem::Address);
    let notice = ed.notice.clone().unwrap();
    assert!(
        notice.contains("printer") && notice.contains("port 8096 closed"),
        "{notice}"
    );
    press(&mut ed, Key::Select);
    let Stage::Keyboard { keyboard, .. } = &ed.stage else {
        panic!("{:?}", ed.stage)
    };
    assert_eq!(
        keyboard.text(),
        "printer",
        "the typed host is kept to correct it"
    );
    press_back(&mut ed);
    assert!(ed.is_picking());
}
