#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn other_cert(dir: &Path) -> PathBuf {
    let key = dir.join("o.key");
    let cert = dir.join("o.crt");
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
            "/CN=production",
        ])
        .arg("-keyout")
        .arg(&key)
        .arg("-out")
        .arg(&cert)
        .output()
        .unwrap();
    assert!(made.status.success());
    cert
}

fn run(target: &Path, release: bool, keyring: Option<&Path>) -> Output {
    let mut cmd = Command::new("bash");
    cmd.arg(repo().join("buildroot/board/tvbench/post-build-pi5.sh"))
        .env("TARGET_DIR", target)
        .env_remove("TVBENCH_RAUC_KEYRING")
        .env_remove("TVBENCH_RELEASE");
    if release {
        cmd.env("TVBENCH_RELEASE", "1");
    }
    if let Some(k) = keyring {
        cmd.env("TVBENCH_RAUC_KEYRING", k);
    }
    cmd.output().unwrap()
}

fn installed(target: &Path) -> Option<Vec<u8>> {
    fs::read(target.join("etc/rauc/ca.pem")).ok()
}

#[test]
fn a_release_with_the_dev_cert_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let dev = repo().join("keys/dev/dev.crt");
    let out = run(dir.path(), true, Some(&dev));
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("development"));
    assert!(installed(dir.path()).is_none());
}

#[test]
fn a_release_with_a_renamed_copy_of_the_dev_cert_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("production-ca.pem");
    fs::copy(repo().join("keys/dev/dev.crt"), &copy).unwrap();
    let out = run(dir.path(), true, Some(&copy));
    assert!(!out.status.success());
    assert!(installed(dir.path()).is_none());
}

#[test]
fn a_release_with_the_dev_cert_in_another_encoding_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let der = dir.path().join("dev.der");
    let conv = Command::new("openssl")
        .args(["x509", "-outform", "DER", "-in"])
        .arg(repo().join("keys/dev/dev.crt"))
        .arg("-out")
        .arg(&der)
        .output()
        .unwrap();
    assert!(conv.status.success());
    let pem = dir.path().join("reencoded.pem");
    let conv = Command::new("openssl")
        .args(["x509", "-inform", "DER", "-in"])
        .arg(&der)
        .arg("-out")
        .arg(&pem)
        .output()
        .unwrap();
    assert!(conv.status.success());
    let mut text = fs::read_to_string(&pem).unwrap();
    text.insert_str(0, "# a comment\n");
    fs::write(&pem, text).unwrap();
    let out = run(dir.path(), true, Some(&pem));
    assert!(!out.status.success());
    assert!(installed(dir.path()).is_none());
}

#[test]
fn a_release_with_no_keyring_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), true, None);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("TVBENCH_RAUC_KEYRING"));
    assert!(installed(dir.path()).is_none());
}

#[test]
fn a_dev_build_with_the_dev_cert_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(dir.path(), false, None);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        installed(dir.path()).unwrap(),
        fs::read(repo().join("keys/dev/dev.crt")).unwrap()
    );
}

#[test]
fn a_release_with_a_different_cert_is_accepted_and_installed() {
    let dir = tempfile::tempdir().unwrap();
    let cert = other_cert(dir.path());
    let out = run(dir.path(), true, Some(&cert));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(installed(dir.path()).unwrap(), fs::read(&cert).unwrap());
}

const BUILDROOT_STUB: &str = r#"#!/bin/sh
set -e
while [ "$1" != make ]; do shift; done
for arg; do
    case $arg in O=*) out=${arg#O=} ;; esac
    goal=$arg
done
build=$out/build/tvbench-local
case $goal in
    tvbench-dirclean) rm -rf "$build" ;;
    BR2_JLEVEL=*)
        mkdir -p "$build" "$out/images"
        if [ ! -f "$build/.stamp_rsynced" ]; then
            cp "$LAUNCHER_SOURCE" "$build/launcher"
            touch "$build/.stamp_rsynced"
        fi
        cp "$build/launcher" "$out/images/tvbench-qemu.img"
        touch "$out/images/rootfs.squashfs"
        ;;
esac
"#;

#[test]
fn build_image_ships_the_source_as_it_is_now_on_a_reused_output_dir() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for sub in [
        "scripts",
        "bin",
        "work/buildroot-2026.11",
        "buildroot/package/tvbench",
    ] {
        fs::create_dir_all(root.join(sub)).unwrap();
    }
    for file in [
        "scripts/build-image.sh",
        "buildroot/package/tvbench/tvbench.mk",
    ] {
        fs::copy(repo().join(file), root.join(file)).unwrap();
    }
    fs::write(root.join("bin/systemd-run"), BUILDROOT_STUB).unwrap();
    fs::set_permissions(
        root.join("bin/systemd-run"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let path = format!(
        "{}:{}",
        root.join("bin").display(),
        std::env::var("PATH").unwrap()
    );
    let source = root.join("launcher.rs");
    for version in ["first", "second"] {
        fs::write(&source, version).unwrap();
        let out = Command::new("bash")
            .arg(root.join("scripts/build-image.sh"))
            .arg("qemu")
            .env("PATH", &path)
            .env("TVBENCH_BUILD_DIR", root.join("work"))
            .env("BR2_DL_DIR", root.join("dl"))
            .env("LAUNCHER_SOURCE", &source)
            .env_remove("TVBENCH_SSH_KEYS")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            fs::read_to_string(root.join("out/tvbench-qemu.img")).unwrap(),
            version
        );
    }
}

#[test]
fn build_image_passes_the_release_variables_through() {
    let script = fs::read_to_string(repo().join("scripts/build-image.sh")).unwrap();
    assert!(script.contains("TVBENCH_RELEASE"));
    assert!(script.contains("TVBENCH_RAUC_KEYRING"));
}
