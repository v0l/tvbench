use std::process::Command;

use tv_store::paths::config_dir;

const CHILD: &str = "TVBENCH_GUARD_CHILD";
const REPORT: &str = "TVBENCH_GUARD_REPORT";

#[test]
fn child_resolves_with_no_config_dir_set() {
    if let Ok(report) = std::env::var(REPORT) {
        std::fs::write(report, config_dir().to_string_lossy().as_bytes()).unwrap();
    }
}

fn run_child(home: &std::path::Path, config_dir_var: Option<&std::path::Path>) -> String {
    let report = home.join("report.txt");
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "child_resolves_with_no_config_dir_set"])
        .env(CHILD, "1")
        .env(REPORT, &report)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env_remove("TVBENCH_CONFIG_DIR")
        .env_remove("TVBENCH_REFUSE_REAL_CONFIG")
        .env_remove("TVBENCH_ALLOW_REAL_CONFIG");
    if let Some(d) = config_dir_var {
        cmd.env("TVBENCH_CONFIG_DIR", d);
    }
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    std::fs::read_to_string(report).unwrap()
}

#[test]
fn a_test_binary_without_a_config_dir_never_resolves_into_home() {
    let home = tempfile::tempdir().unwrap();
    let got = run_child(home.path(), None);
    assert!(!got.starts_with(home.path().to_str().unwrap()), "{got}");
    assert!(!got.contains(".config/tvbench"), "{got}");
    assert!(got.contains("tvbench-test-config-"), "{got}");
    let entries: Vec<_> = std::fs::read_dir(home.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(entries, vec!["report.txt"]);
}

#[test]
fn a_test_sandbox_lives_in_the_target_dir_and_the_next_run_removes_it() {
    let home = tempfile::tempdir().unwrap();
    let first = std::path::PathBuf::from(run_child(home.path(), None));
    assert!(
        first.starts_with(env!("CARGO_TARGET_TMPDIR")),
        "{}",
        first.display()
    );
    let second = std::path::PathBuf::from(run_child(home.path(), None));
    assert_ne!(first, second);
    if std::path::Path::new("/proc/self").exists() {
        assert!(!first.exists(), "{}", first.display());
    }
}

#[test]
fn a_test_binary_with_a_config_dir_resolves_it() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let got = run_child(home.path(), Some(dir.path()));
    assert_eq!(got, dir.path().to_string_lossy());
}
