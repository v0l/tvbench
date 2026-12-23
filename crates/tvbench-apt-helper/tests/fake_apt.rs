#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use tvbench_apt_helper::run::{Config, SECURITY_CONF, handle, security_enabled};
use tvbench_apt_helper::status::{State, Status};

struct Rig {
    dir: tempfile::TempDir,
}

impl Rig {
    fn new(apt_exit: i32) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = dir.path().join("calls.log");
        let apt = format!(
            "#!/bin/sh\necho \"apt-get $*\" >> {log}\ncase \"$*\" in\n*\"-s upgrade\"*)\necho 'Inst libfoo [1.0-1] (1.0-2 Debian:13/stable [arm64])'\necho 'Inst tvbench [0.1.0] (0.1.1 tvbench:stable [arm64])'\n;;\nesac\nexit {apt_exit}\n",
            log = log.display()
        );
        let dpkg = format!(
            "#!/bin/sh\nprintf '%s\\n' \"dpkg-query $*\" >> {log}\necho 'libfoo 1.0-1'\n",
            log = log.display()
        );
        let sysctl = format!(
            "#!/bin/sh\necho \"systemctl $*\" >> {log}\n",
            log = log.display()
        );
        for (name, body) in [
            ("apt-get", apt),
            ("dpkg-query", dpkg),
            ("systemctl", sysctl),
        ] {
            let p = bin.join(name);
            std::fs::write(&p, body).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::create_dir_all(dir.path().join("conf")).unwrap();
        Rig { dir }
    }

    fn cfg(&self) -> Config {
        let d = self.dir.path();
        Config {
            request: d.join("request"),
            status_dir: d.join("status"),
            conf_dir: d.join("conf"),
            reboot_required: d.join("reboot-required"),
            path: Some(d.join("bin").into_os_string()),
        }
    }

    fn ask(&self, line: &str) -> Status {
        std::fs::write(self.dir.path().join("request"), line).unwrap();
        handle(&self.cfg())
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join("calls.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

fn apt_verbs(calls: &[String]) -> Vec<String> {
    calls
        .iter()
        .filter_map(|c| c.strip_prefix("apt-get "))
        .map(|c| c.split_whitespace().last().unwrap().to_string())
        .collect()
}

#[test]
fn check_updates_the_lists_and_names_the_upgradable_packages() {
    let rig = Rig::new(0);
    let s = rig.ask("check\n");
    assert_eq!(s.state, State::Done);
    assert_eq!(s.exit_code, Some(0));
    assert!(s.last_check.is_some());
    assert_eq!(s.upgradable.len(), 2);
    assert_eq!(s.upgradable[0].name, "libfoo");
    assert_eq!(
        (s.upgradable[0].from.as_str(), s.upgradable[0].to.as_str()),
        ("1.0-1", "1.0-2")
    );
    assert_eq!(apt_verbs(&rig.calls()), ["update", "upgrade"]);
    assert!(rig.calls().iter().any(|c| c == "apt-get -q -s upgrade"));
}

#[test]
fn upgrade_only_ever_calls_upgrade_and_keeps_packages() {
    let rig = Rig::new(0);
    let s = rig.ask("upgrade\n");
    assert_eq!(s.state, State::Done);
    let calls = rig.calls();
    let real: Vec<&String> = calls
        .iter()
        .filter(|c| c.starts_with("apt-get") && !c.contains(" -s "))
        .collect();
    assert_eq!(real.len(), 1, "{calls:?}");
    assert!(real[0].ends_with(" upgrade"));
    assert!(real[0].contains("-y"));
    assert!(real[0].contains("APT::Keep-Downloaded-Packages=true"));
    for c in &calls {
        for banned in [
            "dist-upgrade",
            "full-upgrade",
            "remove",
            "purge",
            "install",
            "autoremove",
            "clean",
            "autoclean",
        ] {
            assert!(!c.split_whitespace().any(|w| w == banned), "{c}");
        }
    }
    assert_eq!(s.before.len(), 1);
    assert_eq!(s.after.len(), 1);
    assert!(s.upgradable.is_empty());
}

#[test]
fn every_call_made_for_any_request_is_one_of_the_allowed_commands() {
    let rig = Rig::new(0);
    std::fs::write(rig.dir.path().join("reboot-required"), "").unwrap();
    for line in [
        "check\n",
        "upgrade\n",
        "reboot\n",
        "security-on\n",
        "security-off\n",
    ] {
        rig.ask(line);
    }
    let allowed = [
        "apt-get -q update",
        "apt-get -q -s upgrade",
        "apt-get -y -q -o Dpkg::Options::=--force-confold -o APT::Keep-Downloaded-Packages=true upgrade",
        "systemctl reboot",
    ];
    for c in rig.calls() {
        let dpkg = c.starts_with("dpkg-query -W -f ") && c.ends_with(" libfoo tvbench");
        assert!(
            dpkg || allowed.contains(&c.as_str()),
            "unexpected call: {c}"
        );
    }
}

#[test]
fn refused_lines_never_reach_apt() {
    let rig = Rig::new(0);
    for line in [
        "upgrade; rm -rf /\n",
        "check",
        "dist-upgrade\n",
        "/etc/passwd\n",
        &"x".repeat(500),
    ] {
        let s = rig.ask(line);
        assert_eq!(s.state, State::Refused, "{line:?}");
        assert!(s.error.contains("refused"));
    }
    assert!(rig.calls().is_empty());
}

#[test]
fn the_request_file_is_removed_after_it_is_read() {
    let rig = Rig::new(0);
    rig.ask("check\n");
    assert!(!rig.dir.path().join("request").exists());
    rig.ask("junk\n");
    assert!(!rig.dir.path().join("request").exists());
}

#[test]
fn reboot_is_refused_without_the_marker_and_runs_with_it() {
    let rig = Rig::new(0);
    let s = rig.ask("reboot\n");
    assert_eq!(s.state, State::Refused);
    assert!(rig.calls().is_empty());
    std::fs::write(rig.dir.path().join("reboot-required"), "").unwrap();
    let s = rig.ask("reboot\n");
    assert_eq!(s.state, State::Done);
    assert_eq!(rig.calls(), ["systemctl reboot"]);
    assert!(s.reboot_required);
}

#[test]
fn a_failing_apt_gives_the_exit_code_and_a_plain_error() {
    let rig = Rig::new(100);
    let s = rig.ask("check\n");
    assert_eq!(s.state, State::Failed);
    assert_eq!(s.exit_code, Some(100));
    assert!(s.error.contains("exit code 100"), "{}", s.error);
    assert_eq!(apt_verbs(&rig.calls()), ["update"]);
}

#[test]
fn security_switch_writes_a_security_only_origin_and_reads_back() {
    let rig = Rig::new(0);
    let cfg = rig.cfg();
    assert!(!security_enabled(&cfg.conf_dir));
    let s = rig.ask("security-on\n");
    assert_eq!(s.state, State::Done);
    assert!(s.security_auto);
    assert!(security_enabled(&cfg.conf_dir));
    let text = std::fs::read_to_string(cfg.conf_dir.join(SECURITY_CONF)).unwrap();
    assert!(text.contains("-security"));
    assert!(text.contains("Automatic-Reboot \"false\""));
    assert!(!text.contains("-updates"));
    let s = rig.ask("security-off\n");
    assert!(!s.security_auto);
    assert!(!security_enabled(&cfg.conf_dir));
    assert!(rig.calls().is_empty());
}

#[test]
fn the_status_file_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let s = Status {
        seq: 7,
        state: State::Failed,
        action: "upgrade".into(),
        last_check: Some(1_700_000_000),
        upgradable: vec![tvbench_apt_helper::status::Package {
            name: "a".into(),
            from: "1".into(),
            to: "2".into(),
        }],
        exit_code: Some(100),
        error: "x".into(),
        log: vec!["l1".into(), "l2".into()],
        ..Status::default()
    };
    s.write(dir.path()).unwrap();
    assert_eq!(Status::read(dir.path()), Some(s));
    let mode = std::fs::metadata(status_path(dir.path()))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o644);
}

#[test]
fn an_old_status_file_with_missing_fields_still_reads() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("status.json"), r#"{"state":"done"}"#).unwrap();
    let s = Status::read(dir.path()).unwrap();
    assert_eq!(s.state, State::Done);
    assert!(s.upgradable.is_empty());
}

fn status_path(dir: &Path) -> PathBuf {
    dir.join("status.json")
}
