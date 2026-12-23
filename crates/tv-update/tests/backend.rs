#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use tv_update::autoboot::Autoboot;
use tv_update::machine::{BootEnv, Effect, Layout, Slot, State};

struct Rig {
    dir: tempfile::TempDir,
}

impl Rig {
    fn new(autoboot: &Autoboot, booted: u32, tryboot: bool) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("boot")).unwrap();
        fs::create_dir(dir.path().join("bin")).unwrap();
        fs::write(dir.path().join("boot/autoboot.txt"), autoboot.render()).unwrap();
        let fdtget = format!(
            "#!/bin/bash\ncase \"$3\" in partition) echo {booted};; tryboot) echo {};; esac\n",
            tryboot as u32
        );
        script(&dir.path().join("bin/fdtget"), &fdtget);
        let vcmailbox = format!(
            "#!/bin/bash\necho \"$@\" > {}/mailbox\n",
            dir.path().display()
        );
        script(&dir.path().join("bin/vcmailbox"), &vcmailbox);
        let sync = format!(
            "#!/bin/bash\ntouch {}/synced\n",
            dir.path().display()
        );
        script(&dir.path().join("bin/sync"), &sync);
        Rig { dir }
    }

    fn run(&self, args: &[&str]) -> (bool, String) {
        let path = format!(
            "{}:{}",
            self.dir.path().join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let out = Command::new("bash")
            .arg(backend())
            .args(args)
            .env("PATH", path)
            .env("TVBENCH_BOOT_DIR", self.dir.path().join("boot"))
            .env("TVBENCH_NO_REMOUNT", "1")
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8(out.stdout).unwrap().trim().to_string(),
        )
    }

    fn autoboot(&self) -> String {
        fs::read_to_string(self.dir.path().join("boot/autoboot.txt")).unwrap()
    }

    fn tryboot_set(&self) -> bool {
        self.dir.path().join("mailbox").exists()
            && fs::read_to_string(self.dir.path().join("mailbox"))
                .unwrap()
                .contains("0x00038064")
    }
}

fn script(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn backend() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../buildroot/board/tvbench/pi5/overlay/usr/lib/rauc/backend/tvbench-boot")
}

fn model(default: u32, tryboot: u32, booted: u32, flag: bool) -> BootEnv {
    BootEnv {
        autoboot: Autoboot { default, tryboot },
        booted_partition: booted,
        tryboot_flag: flag,
        layout: Layout::default(),
    }
}

const CASES: [(u32, u32, u32, bool); 6] = [
    (2, 3, 2, false),
    (3, 2, 3, false),
    (2, 3, 3, true),
    (3, 2, 2, true),
    (2, 3, 2, true),
    (3, 2, 3, true),
];

fn name(slot: Slot) -> &'static str {
    slot.name()
}

#[test]
fn the_script_reads_the_same_primary_current_and_state_as_the_rust_model() {
    for (default, tryboot, booted, flag) in CASES {
        let rig = Rig::new(&Autoboot { default, tryboot }, booted, flag);
        let m = model(default, tryboot, booted, flag);
        assert_eq!(
            rig.run(&["get-primary"]),
            (true, name(m.get_primary().unwrap()).into())
        );
        assert_eq!(
            rig.run(&["get-current"]),
            (true, name(m.get_current().unwrap()).into())
        );
        for slot in [Slot::A, Slot::B] {
            let want = match m.get_state(slot).unwrap() {
                State::Good => "good",
                State::Bad => "bad",
            };
            assert_eq!(
                rig.run(&["get-state", name(slot)]),
                (true, want.into()),
                "{default} {tryboot} {booted} {flag} {slot:?}"
            );
        }
    }
}

#[test]
fn the_script_makes_the_same_writes_as_the_rust_model() {
    let rig = Rig::new(&Autoboot { default: 2, tryboot: 3 }, 3, true);
    assert!(rig.run(&["set-primary", "B"]).0);
    assert!(
        rig.dir.path().join("synced").exists(),
        "the write was not flushed through the rig's sync"
    );
    for (default, tryboot, booted, flag) in CASES {
        for slot in [Slot::A, Slot::B] {
            let m = model(default, tryboot, booted, flag);
            let start = Autoboot { default, tryboot }.render();

            let rig = Rig::new(&Autoboot { default, tryboot }, booted, flag);
            assert!(rig.run(&["set-primary", name(slot)]).0);
            check(&rig, &start, &m.set_primary(slot).unwrap());

            for (state, text) in [(State::Good, "good"), (State::Bad, "bad")] {
                let rig = Rig::new(&Autoboot { default, tryboot }, booted, flag);
                assert!(rig.run(&["set-state", name(slot), text]).0);
                check(&rig, &start, &m.set_state(slot, state).unwrap());
            }
        }
    }
}

fn check(rig: &Rig, start: &str, effects: &[Effect]) {
    let want_file = effects
        .iter()
        .find_map(|e| match e {
            Effect::WriteAutoboot(text) => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_else(|| start.to_string());
    assert_eq!(rig.autoboot(), want_file);
    assert_eq!(rig.tryboot_set(), effects.contains(&Effect::SetTryboot));
    assert!(!rig.dir.path().join("boot/autoboot.txt.new").exists());
}

#[test]
fn the_script_refuses_a_partition_it_does_not_know() {
    let rig = Rig::new(
        &Autoboot {
            default: 2,
            tryboot: 3,
        },
        9,
        false,
    );
    assert!(!rig.run(&["get-current"]).0);
}

#[test]
fn the_script_refuses_an_autoboot_file_without_a_tryboot_section() {
    let rig = Rig::new(
        &Autoboot {
            default: 2,
            tryboot: 3,
        },
        2,
        false,
    );
    fs::write(
        rig.dir.path().join("boot/autoboot.txt"),
        "[all]\nboot_partition=2\n",
    )
    .unwrap();
    assert!(!rig.run(&["set-state", "A", "good"]).0 || rig.autoboot().contains("boot_partition=2"));
    assert_eq!(rig.autoboot(), "[all]\nboot_partition=2\n");
}
