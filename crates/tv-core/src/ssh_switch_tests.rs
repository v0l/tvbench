use std::path::Path;
use std::process::Command;

use crate::ssh_switch::{From, SshSwitch, fingerprint};

const SCRIPT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../buildroot/board/tvbench/overlay/usr/libexec/tvbench-ssh-switch"
);
const PUB: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIO4yaWNVnzHBTJPsteGoXe3lL7/kdaTqEQc0SEWWb1/O t";

const CASES: [(Option<&str>, Option<&str>, bool, From); 11] = [
    (None, None, true, From::Default),
    (Some(""), None, true, From::Default),
    (Some("off\n"), None, false, From::Flag),
    (Some("on\n"), None, true, From::Flag),
    (Some("off"), Some(""), false, From::Flag),
    (Some("banana\n"), None, true, From::BadFlag),
    (Some("off\non\n"), None, true, From::BadFlag),
    (Some("on\n"), Some("TVBENCH_SSH=off\n"), false, From::Boot),
    (
        Some("on\n"),
        Some("TVBENCH_QUALITY=low\r\nTVBENCH_SSH=\"off\"\r\n"),
        false,
        From::Boot,
    ),
    (Some("on\n"), Some("#TVBENCH_SSH=off\n"), true, From::Flag),
    (Some("off\n"), Some("TVBENCH_SSH=on\n"), false, From::Flag),
];

fn switch(dir: &Path, flag: Option<&str>, boot: Option<&str>) -> SshSwitch {
    let ssh = dir.join("ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    if let Some(f) = flag {
        std::fs::write(ssh.join("enabled"), f).unwrap();
    }
    if let Some(b) = boot {
        std::fs::write(dir.join("tvbench.env"), b).unwrap();
    }
    SshSwitch::new(ssh, dir.join("tvbench.env"))
}

#[test]
fn the_flag_and_the_boot_env_decide_the_state() {
    for (flag, boot, on, from) in CASES {
        let d = tempfile::tempdir().unwrap();
        let s = switch(d.path(), flag, boot).read();
        assert_eq!((s.on, s.from), (on, from), "{flag:?} {boot:?}");
    }
}

#[test]
fn the_root_script_decides_the_same_as_the_launcher() {
    for (flag, boot, on, _) in CASES {
        let d = tempfile::tempdir().unwrap();
        switch(d.path(), flag, boot);
        let out = Command::new("sh")
            .arg(SCRIPT)
            .arg("state")
            .env("TVBENCH_SSH_DIR", d.path().join("ssh"))
            .env("TVBENCH_BOOT_ENV", d.path().join("tvbench.env"))
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            said.trim(),
            if on { "on" } else { "off" },
            "{flag:?} {boot:?}"
        );
    }
}

#[test]
fn setting_the_switch_writes_one_word() {
    let d = tempfile::tempdir().unwrap();
    let s = switch(d.path(), Some("garbage that is long\n"), None);
    s.set(false).unwrap();
    assert_eq!(
        std::fs::read_to_string(d.path().join("ssh/enabled")).unwrap(),
        "off\n"
    );
    s.set(true).unwrap();
    assert_eq!(
        std::fs::read_to_string(d.path().join("ssh/enabled")).unwrap(),
        "on\n"
    );
}

#[test]
fn a_failed_write_reports_it_and_leaves_the_state() {
    let d = tempfile::tempdir().unwrap();
    let s = switch(d.path(), None, None);
    std::fs::create_dir(d.path().join("ssh/enabled")).unwrap();
    let before = s.read();
    assert!(s.set(false).is_err());
    assert_eq!(s.read(), before);
}

#[test]
fn facts_come_from_what_root_published() {
    let d = tempfile::tempdir().unwrap();
    let s = switch(d.path(), None, None);
    assert_eq!(s.facts().fingerprint, None);
    assert_eq!(s.facts().keys, None);
    std::fs::write(
        d.path().join("ssh/dropbear_ed25519_host_key.pub"),
        format!("{PUB}\n"),
    )
    .unwrap();
    std::fs::write(d.path().join("ssh/authorized_keys.count"), "2\n").unwrap();
    assert_eq!(s.facts().keys, Some(2));
    assert_eq!(s.facts().fingerprint, fingerprint(PUB));
}

#[test]
fn the_fingerprint_matches_ssh_keygen() {
    assert_eq!(
        fingerprint(PUB).as_deref(),
        Some("SHA256:5K1ELwdP1/jGTEqdEeYcMZkwZsZ/dKO/qBDBVkIOvEo")
    );
    assert_eq!(fingerprint("not a key"), None);
}
