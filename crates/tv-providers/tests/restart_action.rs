#![cfg(all(feature = "remote", unix))]

use std::os::unix::fs::PermissionsExt;

use tv_core::registry::Registry;
use tv_core::sources::Values;
use tv_providers::remote::RemoteProvider;

const BIN: &str = env!("CARGO_BIN_EXE_tvbench-demo-provider");

#[test]
fn restart_reports_the_last_stderr_lines_of_the_program() {
    let dir = std::env::temp_dir().join(format!("tvb-restart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("noisy.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/bash\necho one >&2\necho two >&2\necho three >&2\necho four >&2\nexec {BIN}\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = serde_json::json!({ "id": "noisy" });
    let provider = RemoteProvider::spawn("noisy", &script.to_string_lossy(), &[], &config).unwrap();
    let mut registry = Registry::new();
    tv_providers::register_all(&mut registry);
    let connector = registry.connector("remote").unwrap();
    let mut values = Values::new();
    values.insert("id".into(), "noisy".into());
    let text = connector
        .action("restart", &values, None, &Values::new())
        .unwrap();
    assert!(text.starts_with("Restarted"), "{text}");
    assert!(!text.contains("one"), "{text}");
    for line in ["two", "three", "four"] {
        assert!(text.contains(line), "{text}");
    }
    drop(provider);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_remote_spec_offers_a_restart_action_and_radio_an_add_station_action() {
    let mut registry = Registry::new();
    tv_providers::register_all(&mut registry);
    assert!(
        registry
            .config_spec("remote")
            .unwrap()
            .actions
            .iter()
            .any(|a| a.key == "restart")
    );
    assert!(
        registry
            .config_spec("radio")
            .unwrap()
            .actions
            .iter()
            .any(|a| a.key == "add_station")
    );
}
