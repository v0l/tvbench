use tvbench_apt_helper::request::{MAX_REQUEST_BYTES, Refusal, Request};

#[test]
fn every_allowed_line_is_accepted() {
    for (line, want) in [
        ("check\n", Request::Check),
        ("upgrade\n", Request::Upgrade),
        ("reboot\n", Request::Reboot),
        ("security-on\n", Request::SecurityOn),
        ("security-off\n", Request::SecurityOff),
    ] {
        assert_eq!(Request::parse(line.as_bytes()), Ok(want), "{line:?}");
        assert_eq!(want.line(), line);
    }
}

#[test]
fn refused_lines_are_refused() {
    let long = format!("{}\n", "a".repeat(MAX_REQUEST_BYTES * 4));
    let table: Vec<(&[u8], Refusal)> = vec![
        (b"", Refusal::Empty),
        (b"\n", Refusal::Unknown),
        (b"check", Refusal::MissingNewline),
        (b"upgrade", Refusal::MissingNewline),
        (b"upgrade; rm -rf /\n", Refusal::Unknown),
        (b"upgrade && reboot\n", Refusal::Unknown),
        (b"check\nupgrade\n", Refusal::Unknown),
        (b"check\n\n", Refusal::Unknown),
        (b"check\r\n", Refusal::Unknown),
        (b" check\n", Refusal::Unknown),
        (b"check \n", Refusal::Unknown),
        (b"CHECK\n", Refusal::Unknown),
        (b"$(reboot)\n", Refusal::Unknown),
        (b"`reboot`\n", Refusal::Unknown),
        (b"check|sh\n", Refusal::Unknown),
        (b"/usr/bin/apt-get\n", Refusal::Unknown),
        (b"../../etc/passwd\n", Refusal::Unknown),
        (b"dist-upgrade\n", Refusal::Unknown),
        (b"full-upgrade\n", Refusal::Unknown),
        (b"remove\n", Refusal::Unknown),
        (b"install foo\n", Refusal::Unknown),
        (b"check\0\n", Refusal::Unknown),
        (long.as_bytes(), Refusal::TooLong),
    ];
    for (line, why) in table {
        assert_eq!(
            Request::parse(line),
            Err(why),
            "{:?}",
            String::from_utf8_lossy(line)
        );
    }
}

#[cfg(unix)]
#[test]
fn a_symlink_request_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("real"), "check\n").unwrap();
    std::os::unix::fs::symlink(dir.path().join("real"), dir.path().join("request")).unwrap();
    assert!(tvbench_apt_helper::run::read_request(&dir.path().join("request")).is_err());
}

#[test]
fn the_helper_refuses_every_user_but_root() {
    assert!(tvbench_apt_helper::require_root(0).is_ok());
    for uid in [1, 100, 1000, 65534, u32::MAX] {
        assert!(tvbench_apt_helper::require_root(uid).is_err(), "{uid}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn the_binary_exits_with_two_and_touches_nothing_when_not_root() {
    if std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .contains("Uid:\t0\t")
    {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let request = dir.path().join("request");
    std::fs::write(&request, "check\n").unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tvbench-apt-helper"))
        .env("TVBENCH_APT_REQUEST", &request)
        .env("TVBENCH_APT_STATUS_DIR", dir.path().join("status"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("must run as root"));
    assert!(request.exists());
    assert!(!dir.path().join("status").exists());
}
