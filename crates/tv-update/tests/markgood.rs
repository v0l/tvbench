#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

struct Rig {
    dir: tempfile::TempDir,
}

fn script(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn markgood() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../buildroot/board/tvbench/pi5/overlay/usr/libexec/tvbench-markgood")
}

impl Rig {
    fn new(tryboot: bool) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("bin")).unwrap();
        let log = dir.path().join("calls");
        script(
            &dir.path().join("bin/fdtget"),
            &format!("#!/bin/bash\necho {}\n", tryboot as u32),
        );
        script(
            &dir.path().join("bin/rauc"),
            &format!("#!/bin/bash\necho \"rauc $*\" >> {}\n", log.display()),
        );
        script(
            &dir.path().join("bin/systemctl"),
            &format!("#!/bin/bash\necho \"systemctl $*\" >> {}\n", log.display()),
        );
        Rig { dir }
    }

    fn frame(&self) -> PathBuf {
        self.dir.path().join("run/first-frame")
    }

    fn command(&self, timeout: u32) -> Command {
        let path = format!(
            "{}:{}",
            self.dir.path().join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let mut cmd = Command::new("bash");
        cmd.arg(markgood())
            .env("PATH", path)
            .env("TVBENCH_FIRST_FRAME", self.frame())
            .env("TVBENCH_MARKGOOD_TIMEOUT", timeout.to_string())
            .env("TVBENCH_FDT", "/nonexistent");
        cmd
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.dir.path().join("calls")).unwrap_or_default()
    }
}

#[test]
fn mark_good_runs_only_after_the_frame_file_appears() {
    let rig = Rig::new(true);
    let frame = rig.frame();
    fs::create_dir_all(frame.parent().unwrap()).unwrap();
    let mut child = rig.command(30).spawn().unwrap();
    thread::sleep(Duration::from_millis(2500));
    assert_eq!(rig.calls(), "");
    assert!(child.try_wait().unwrap().is_none());
    fs::write(&frame, b"1\n").unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(rig.calls(), "rauc status mark-good\n");
}

#[test]
fn a_trial_with_no_frame_reboots_and_never_marks_good() {
    let rig = Rig::new(true);
    let out = rig.command(2).output().unwrap();
    assert!(out.status.success());
    assert_eq!(rig.calls(), "systemctl reboot\n");
    assert!(String::from_utf8_lossy(&out.stderr).contains("rebooting to the old slot"));
}

#[test]
fn a_normal_boot_with_no_frame_does_nothing() {
    let rig = Rig::new(false);
    let out = rig.command(2).output().unwrap();
    assert!(out.status.success());
    assert_eq!(rig.calls(), "");
    assert!(String::from_utf8_lossy(&out.stderr).contains("leaving the slot alone"));
}
