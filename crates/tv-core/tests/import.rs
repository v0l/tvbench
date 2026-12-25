use std::fs;
use std::path::{Path, PathBuf};

use tv_core::store;

fn fixture_dir(name: &str) -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/old_config");
    let dir = std::env::temp_dir().join(format!("tvb-import-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for e in fs::read_dir(src).unwrap().flatten() {
        fs::copy(e.path(), dir.join(e.file_name())).unwrap();
    }
    dir
}

#[test]
fn the_first_start_imports_every_old_file_once_and_renames_the_originals() {
    let dir = fixture_dir("first");
    let store = store::config_store(&dir).unwrap();
    let reports = store::take_import_reports(&dir);
    let report = reports.last().unwrap();
    let names: Vec<&str> = report.files.iter().map(|(f, _)| f.as_str()).collect();
    for f in [
        "providers.toml",
        "credentials.json",
        "audio.toml",
        "subtitles.json",
        "setup-done",
    ] {
        assert!(names.contains(&f), "{f} not imported: {names:?}");
    }
    println!("{}", report.line());
    let providers = store.providers().unwrap();
    assert_eq!(providers.len(), 2);
    assert_eq!(providers[0].id, "jellyfin");
    assert_eq!(
        providers[1].options.get("plan").map(String::as_str),
        Some("astra-28.2e")
    );
    assert_eq!(
        store.secret("jellyfin").as_deref(),
        Some("redacted-user:redacted-token")
    );
    assert!(store.setup_done());
    assert!(
        store
            .setting_raw("audio")
            .unwrap()
            .unwrap()
            .contains("USB:0")
    );
    assert!(
        store
            .setting_raw("subtitles")
            .unwrap()
            .unwrap()
            .contains("false")
    );
    for f in [
        "providers.toml",
        "credentials.json",
        "audio.toml",
        "subtitles.json",
        "setup-done",
    ] {
        assert!(!dir.join(f).exists(), "{f} still in place");
        assert!(
            dir.join(format!("{f}.imported")).exists(),
            "{f}.imported missing"
        );
    }
    assert_eq!(
        store.meta("import.providers.toml").unwrap().unwrap().len(),
        64
    );
    assert!(store.meta("imported_at").unwrap().is_some());
    assert_eq!(
        store.meta("schema_version").unwrap().unwrap(),
        tv_store::CONFIG_SCHEMA.to_string()
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_second_start_imports_nothing_and_leaves_later_edits_alone() {
    let dir = fixture_dir("second");
    let first = store::config_store(&dir).unwrap();
    assert!(!store::take_import_reports(&dir).is_empty());
    first.set_setting_raw("audio", "{\"volume\":10}").unwrap();
    first.set_secret("later", "s").unwrap();
    let before = (
        first.providers().unwrap(),
        first.secrets().unwrap(),
        first.meta_with_prefix("import.").unwrap(),
    );
    store::forget_cached(&dir);
    let second = store::config_store(&dir).unwrap();
    assert!(
        store::take_import_reports(&dir).is_empty(),
        "a second start imported something"
    );
    let after = (
        second.providers().unwrap(),
        second.secrets().unwrap(),
        second.meta_with_prefix("import.").unwrap(),
    );
    assert_eq!(before, after);
    assert_eq!(
        second.setting_raw("audio").unwrap().unwrap(),
        "{\"volume\":10}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn importing_twice_in_one_process_start_does_not_double_anything() {
    let dir = fixture_dir("twice");
    let a = store::config_store(&dir).unwrap();
    let n = a.providers().unwrap().len();
    let _ = store::take_import_reports(&dir);
    let b = store::config_store(&dir).unwrap();
    assert!(store::take_import_reports(&dir).is_empty());
    assert_eq!(b.providers().unwrap().len(), n);
    assert_eq!(b.secret_references().unwrap().len(), 1);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_pi_first_boot_file_set_starts_configured() {
    let dir = std::env::temp_dir().join(format!("tvb-import-pi-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/old_config");
    for f in ["providers.toml", "credentials.json", "setup-done"] {
        fs::copy(src.join(f), dir.join(f)).unwrap();
    }
    assert!(store::is_configured(&dir));
    let cfg = tv_core::sources::manage::load(&dir).unwrap();
    assert_eq!(cfg.providers.len(), 2);
    let creds = store::credentials_at(&dir);
    assert!(creds.get("jellyfin").is_some());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_broken_providers_file_is_kept_copied_and_reported_not_imported() {
    let dir = std::env::temp_dir().join(format!("tvb-import-bad-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("providers.toml"), "[[provider]\nid=").unwrap();
    let err = tv_core::sources::manage::load(&dir).unwrap_err();
    assert!(err.contains("providers.toml.bak"), "{err}");
    assert_eq!(
        fs::read_to_string(dir.join("providers.toml")).unwrap(),
        "[[provider]\nid="
    );
    assert_eq!(
        fs::read_to_string(dir.join("providers.toml.bak")).unwrap(),
        "[[provider]\nid="
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_key_that_names_this_device_never_leaves_it_in_an_export() {
    let dir = fixture_dir("device-only");
    let creds = store::credentials_at(&dir);
    for reference in store::DEVICE_ONLY_SECRETS {
        creds.set(reference, "device-only-canary").unwrap();
    }
    let with = store::export_toml(&dir, true).unwrap();
    assert!(
        with.contains("redacted-token"),
        "source secrets are still exported when asked"
    );
    assert!(
        !with.contains("device-only-canary"),
        "a device's own key would make two devices look like one"
    );
    for reference in store::DEVICE_ONLY_SECRETS {
        assert!(
            !with.contains(reference),
            "{reference} is named in the export"
        );
        assert_eq!(
            creds.get(reference).as_deref(),
            Some("device-only-canary"),
            "the key is still on the device"
        );
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn export_leaves_secrets_out_unless_asked_and_import_round_trips() {
    let dir = fixture_dir("export");
    let plain = store::export_toml(&dir, false).unwrap();
    assert!(!plain.contains("redacted-token") && plain.contains("media2go"));
    let with = store::export_toml(&dir, true).unwrap();
    assert!(with.contains("redacted-token"));
    let other = std::env::temp_dir().join(format!("tvb-import-rt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&other);
    assert_eq!(store::import_toml(&other, &with).unwrap(), 2);
    assert_eq!(store::export_toml(&other, false).unwrap(), plain);
    assert_eq!(
        store::credentials_at(&other).get("jellyfin"),
        Some("redacted-user:redacted-token".to_string())
    );
    let _ = fs::remove_dir_all(dir);
    let _ = fs::remove_dir_all(other);
}
