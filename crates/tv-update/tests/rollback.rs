use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tv_update::machine::{Slot, State};
use tv_update::sim::{Bundle, Content, Device, InstallError, Outcome, TRIAL_TIMEOUT};

const DEV: &str = "dev";
const OTHER: &str = "other";

#[derive(Clone, Copy)]
enum Launcher {
    ExitsAtStart,
    HangsBeforeFirstFrame,
    DrawsButWrongKey,
}

impl Launcher {
    fn payload(self) -> &'static str {
        match self {
            Launcher::ExitsAtStart => "#!/bin/sh\nexit 1\n",
            Launcher::HangsBeforeFirstFrame => "#!/bin/sh\nexec sleep infinity\n",
            Launcher::DrawsButWrongKey => "#!/bin/sh\nexec tvbench\n",
        }
    }

    fn version(self) -> &'static str {
        match self {
            Launcher::ExitsAtStart => "2.0.0",
            Launcher::HangsBeforeFirstFrame => "2.0.1",
            Launcher::DrawsButWrongKey => "2.0.2",
        }
    }
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn rauc() -> Option<String> {
    let candidate = std::env::var("RAUC").unwrap_or_else(|_| "rauc".into());
    Command::new(&candidate)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|_| candidate)
}

fn wrong_key(dir: &Path) -> (PathBuf, PathBuf) {
    let key = dir.join("wrong.key");
    let cert = dir.join("wrong.crt");
    let made = Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-nodes",
            "-days",
            "2",
            "-subj",
            "/CN=wrong",
        ])
        .args(["-addext", "keyUsage=digitalSignature"])
        .arg("-keyout")
        .arg(&key)
        .arg("-out")
        .arg(&cert)
        .output()
        .unwrap();
    assert!(made.status.success());
    (key, cert)
}

fn build(rauc: &str, dir: &Path, which: Launcher) -> PathBuf {
    let name = which.version();
    let images = dir.join(format!("images-{name}"));
    fs::create_dir(&images).unwrap();
    let mut rootfs = which.payload().as_bytes().to_vec();
    rootfs.extend((0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8));
    fs::write(images.join("rootfs.squashfs"), rootfs).unwrap();
    fs::write(images.join("boot.vfat"), vec![9u8; 100_000]).unwrap();
    let out = dir.join(format!("out-{name}"));
    let mut cmd = Command::new("bash");
    cmd.arg(repo().join("scripts/build-bundle.sh"))
        .arg("pi5")
        .env("RAUC", rauc)
        .env("TVBENCH_IMAGES", &images)
        .env("TVBENCH_BUNDLE_OUT", &out)
        .env("TVBENCH_VERSION", name);
    if matches!(which, Launcher::DrawsButWrongKey) {
        let (key, cert) = wrong_key(dir);
        cmd.env("TVBENCH_RAUC_KEY", key)
            .env("TVBENCH_RAUC_CERT", cert);
    }
    let built = cmd.output().unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    out.join("tvbench-pi5.raucb")
}

fn signer_of(rauc: &str, bundle: &Path) -> &'static str {
    let verified = Command::new(rauc)
        .arg("info")
        .arg(format!(
            "--keyring={}",
            repo().join("keys/dev/dev.crt").display()
        ))
        .arg(bundle)
        .output()
        .unwrap();
    if verified.status.success() {
        DEV
    } else {
        OTHER
    }
}

fn sim_bundle(which: Launcher, signer: &str) -> Bundle {
    match which {
        Launcher::ExitsAtStart => Bundle::launcher_exits_at_start(which.version(), signer),
        Launcher::HangsBeforeFirstFrame => {
            Bundle::hangs_before_first_frame(which.version(), signer)
        }
        Launcher::DrawsButWrongKey => Bundle::good(which.version(), signer),
    }
}

fn version_of(device: &Device, slot: Slot) -> String {
    match device.slot(slot) {
        Content::Complete { version, .. } => version.clone(),
        Content::Partial => "partial".into(),
    }
}

fn settled_device() -> Device {
    let mut d = Device::new("1.0.0", DEV);
    d.boot();
    d
}

fn assert_rolled_back(d: &mut Device, failed: Slot) {
    let boots = d.boot_until_stable(4);
    assert_eq!(boots.len(), 2);
    assert_eq!(boots[0].slot, failed);
    assert!(boots[0].trial);
    assert_eq!(boots[0].outcome, Outcome::TimedOutAndRebooted);
    assert_eq!(boots[1].slot, Slot::A);
    assert!(!boots[1].trial);
    assert_eq!(boots[1].outcome, Outcome::Stable);
    assert_eq!(d.default_slot(), Slot::A);
    assert_eq!(d.slot_state(Slot::A), State::Good);
    assert_eq!(d.slot_state(failed), State::Bad);
    assert!(!d.tryboot_pending);
    for _ in 0..3 {
        let again = d.boot();
        assert_eq!(again.slot, Slot::A);
        assert!(!again.trial);
        assert_eq!(again.outcome, Outcome::Stable);
    }
    assert_eq!(d.slot_state(failed), State::Bad);
    assert_eq!(version_of(d, Slot::A), "1.0.0");
}

#[test]
fn a_bundle_whose_launcher_exits_at_start_returns_to_the_old_slot() {
    let Some(rauc) = rauc() else {
        eprintln!("rauc not installed, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let which = Launcher::ExitsAtStart;
    let bundle = build(&rauc, dir.path(), which);
    let signer = signer_of(&rauc, &bundle);
    assert_eq!(signer, DEV);
    let mut d = settled_device();
    let start = d.clock;
    d.install(&sim_bundle(which, signer), None).unwrap();
    assert_rolled_back(&mut d, Slot::B);
    assert!(d.clock - start >= TRIAL_TIMEOUT);
}

#[test]
fn a_bundle_that_hangs_before_the_first_frame_returns_to_the_old_slot() {
    let Some(rauc) = rauc() else {
        eprintln!("rauc not installed, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let which = Launcher::HangsBeforeFirstFrame;
    let bundle = build(&rauc, dir.path(), which);
    let signer = signer_of(&rauc, &bundle);
    assert_eq!(signer, DEV);
    let mut d = settled_device();
    d.install(&sim_bundle(which, signer), None).unwrap();
    assert_rolled_back(&mut d, Slot::B);
}

#[test]
fn a_bundle_that_draws_but_is_signed_by_the_wrong_key_is_never_written() {
    let Some(rauc) = rauc() else {
        eprintln!("rauc not installed, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let which = Launcher::DrawsButWrongKey;
    let bundle = build(&rauc, dir.path(), which);
    let signer = signer_of(&rauc, &bundle);
    assert_eq!(signer, OTHER);
    let mut d = settled_device();
    let before = d.autoboot_file.clone();
    assert_eq!(
        d.install(&sim_bundle(which, signer), None),
        Err(InstallError::WrongKey)
    );
    assert_eq!(d.autoboot_file, before);
    assert!(!d.tryboot_pending);
    assert_eq!(version_of(&d, Slot::B), "1.0.0");
    let boot = d.boot();
    assert_eq!(boot.slot, Slot::A);
    assert!(!boot.trial);
    assert_eq!(d.slot_state(Slot::A), State::Good);
}

#[test]
fn a_broken_slot_does_not_block_the_next_good_update() {
    let mut d = settled_device();
    d.install(&Bundle::hangs_before_first_frame("2.0.1", DEV), None)
        .unwrap();
    assert_rolled_back(&mut d, Slot::B);
    d.install(&Bundle::good("2.1.0", DEV), None).unwrap();
    let boots = d.boot_until_stable(3);
    assert_eq!(boots[0].slot, Slot::B);
    assert_eq!(boots[0].outcome, Outcome::Committed);
    assert_eq!(d.default_slot(), Slot::B);
    assert_eq!(d.slot_state(Slot::B), State::Good);
}
