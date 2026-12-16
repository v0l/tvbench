use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use tv_core::power_request::{PowerAction, REQUEST_FILE, write_request};

struct Rig {
    root: PathBuf,
}

impl Rig {
    fn new(name: &str) -> Rig {
        let root =
            std::env::temp_dir().join(format!("tvbench-power-bin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("run")).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        for tool in ["systemctl", "cec-ctl"] {
            let p = root.join("bin").join(tool);
            std::fs::write(
                &p,
                format!(
                    "#!/bin/sh\necho \"{tool} $*\" >> \"{}/ran\"\n",
                    root.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let uid = std::fs::metadata(&root).unwrap().uid();
        std::fs::write(
            root.join("passwd"),
            format!("root:x:0:0:r:/root:/bin/sh\ntvbench:x:{uid}:{uid}:t:/:/bin/false\n"),
        )
        .unwrap();
        Rig { root }
    }

    fn run(&self) {
        let status = Command::new(env!("CARGO_BIN_EXE_tvbench-power"))
            .env("PATH", self.root.join("bin"))
            .env("TVBENCH_POWER_DIR", self.root.join("run"))
            .env("TVBENCH_POWER_PASSWD", self.root.join("passwd"))
            .status()
            .unwrap();
        assert!(status.success());
    }

    fn ran(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.join("ran"))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    fn request(&self) -> PathBuf {
        self.root.join("run").join(REQUEST_FILE)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn expected(a: PowerAction) -> String {
    let (program, args) = a.command();
    format!("{program} {}", args.join(" "))
}

#[test]
fn each_word_runs_exactly_its_fixed_command() {
    for a in PowerAction::ALL {
        let r = Rig::new(a.name());
        write_request(&r.root.join("run"), a).unwrap();
        r.run();
        assert_eq!(r.ran(), vec![expected(a)], "{}", a.name());
        assert!(!r.request().exists());
    }
    assert_eq!(expected(PowerAction::PowerOff), "systemctl poweroff");
    assert_eq!(expected(PowerAction::Reboot), "systemctl reboot");
    assert_eq!(
        expected(PowerAction::RestartLauncher),
        "systemctl restart tvbench.service"
    );
    assert_eq!(expected(PowerAction::TvStandby), "cec-ctl --to 0 --standby");
    assert_eq!(
        expected(PowerAction::TvOn),
        "cec-ctl --to 0 --image-view-on"
    );
}

#[test]
fn hostile_requests_run_nothing_and_are_deleted() {
    let r = Rig::new("hostile");
    for text in [
        "",
        "poweroff extra",
        "poweroff\nreboot\n",
        "$(reboot)",
        "poweroff; reboot",
        "../etc/passwd",
        "systemctl poweroff",
    ] {
        std::fs::write(r.request(), text).unwrap();
        r.run();
        assert!(!r.request().exists(), "{text:?}");
    }
    assert_eq!(r.ran(), Vec::<String>::new());
}

#[test]
fn a_symlink_request_runs_nothing() {
    let r = Rig::new("link");
    let real = r.root.join("elsewhere");
    std::fs::write(&real, "poweroff\n").unwrap();
    std::os::unix::fs::symlink(&real, r.request()).unwrap();
    r.run();
    assert_eq!(r.ran(), Vec::<String>::new());
    assert!(real.exists());
}

#[test]
fn a_request_owned_by_a_stranger_runs_nothing() {
    let r = Rig::new("stranger");
    write_request(&r.root.join("run"), PowerAction::PowerOff).unwrap();
    std::fs::write(r.root.join("passwd"), "root:x:0:0:r:/root:/bin/sh\n").unwrap();
    r.run();
    assert_eq!(r.ran(), Vec::<String>::new());
    assert!(!r.request().exists());
}

#[test]
fn nothing_to_do_without_a_request() {
    let r = Rig::new("empty");
    r.run();
    assert_eq!(r.ran(), Vec::<String>::new());
    assert!(Path::new(&r.root).exists());
}
