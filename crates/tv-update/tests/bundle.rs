#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

fn images(dir: &Path) -> PathBuf {
    let images = dir.join("images");
    fs::create_dir(&images).unwrap();
    fs::write(
        images.join("rootfs.squashfs"),
        (0..300_000u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
            .collect::<Vec<u8>>(),
    )
    .unwrap();
    fs::write(images.join("boot.vfat"), vec![9u8; 200_000]).unwrap();
    images
}

fn build(rauc: &str, images: &Path, out: &Path, extra: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new("bash");
    cmd.arg(repo().join("scripts/build-bundle.sh"))
        .arg("pi5")
        .env("RAUC", rauc)
        .env("TVBENCH_IMAGES", images)
        .env("TVBENCH_BUNDLE_OUT", out)
        .env("TVBENCH_VERSION", "9.9.9");
    for (k, v) in extra {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

fn info(rauc: &str, bundle: &Path, keyring: &Path) -> Output {
    Command::new(rauc)
        .arg("info")
        .arg(format!("--keyring={}", keyring.display()))
        .arg(bundle)
        .output()
        .unwrap()
}

#[test]
fn the_dev_key_builds_a_bundle_the_dev_keyring_accepts_and_another_keyring_rejects() {
    let Some(rauc) = rauc() else {
        eprintln!("rauc not installed, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let images = images(dir.path());
    let out = dir.path().join("out");
    let built = build(&rauc, &images, &out, &[]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let bundle = out.join("tvbench-pi5.raucb");
    assert!(bundle.exists());

    let dev = repo().join("keys/dev/dev.crt");
    let ok = info(&rauc, &bundle, &dev);
    let text = String::from_utf8_lossy(&ok.stdout);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(text.contains("tvbench-pi5"), "{text}");
    assert!(text.contains("9.9.9"), "{text}");

    let other = dir.path().join("other.crt");
    let other_key = dir.path().join("other.key");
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
            "/CN=other",
        ])
        .args(["-addext", "keyUsage=digitalSignature"])
        .arg("-keyout")
        .arg(&other_key)
        .arg("-out")
        .arg(&other)
        .output()
        .unwrap();
    assert!(made.status.success());
    let bad = info(&rauc, &bundle, &other);
    assert!(
        !bad.status.success(),
        "a bundle signed by the dev key must not verify against another keyring"
    );
}

#[test]
fn a_bundle_signed_with_another_key_is_rejected_by_the_dev_keyring() {
    let Some(rauc) = rauc() else {
        eprintln!("rauc not installed, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let images = images(dir.path());
    let out = dir.path().join("out");
    let key = dir.path().join("k.key");
    let cert = dir.path().join("k.crt");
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
    let built = build(
        &rauc,
        &images,
        &out,
        &[
            ("TVBENCH_RAUC_KEY", key.to_str().unwrap()),
            ("TVBENCH_RAUC_CERT", cert.to_str().unwrap()),
        ],
    );
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let bundle = out.join("tvbench-pi5.raucb");
    assert!(
        !info(&rauc, &bundle, &repo().join("keys/dev/dev.crt"))
            .status
            .success()
    );
    assert!(info(&rauc, &bundle, &cert).status.success());
}

#[test]
fn a_corrupt_bundle_fails_verification() {
    let Some(rauc) = rauc() else {
        eprintln!("rauc not installed, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let images = images(dir.path());
    let out = dir.path().join("out");
    assert!(build(&rauc, &images, &out, &[]).status.success());
    let bundle = out.join("tvbench-pi5.raucb");
    let mut bytes = fs::read(&bundle).unwrap();
    let len = bytes.len();
    bytes[len / 4] ^= 0xff;
    fs::write(&bundle, &bytes).unwrap();
    let dev = repo().join("keys/dev/dev.crt");
    let extract = Command::new(&rauc)
        .arg("extract")
        .arg(format!("--keyring={}", dev.display()))
        .arg(&bundle)
        .arg(dir.path().join("x"))
        .output()
        .unwrap();
    let verified = info(&rauc, &bundle, &dev);
    assert!(
        !extract.status.success() || !verified.status.success(),
        "a flipped byte must not extract and verify cleanly"
    );
}

#[test]
fn a_release_build_refuses_the_dev_key() {
    let dir = tempfile::tempdir().unwrap();
    let images = images(dir.path());
    let out = dir.path().join("out");
    let r = build("true", &images, &out, &[("TVBENCH_RELEASE", "1")]);
    assert!(!r.status.success());
    assert!(String::from_utf8_lossy(&r.stderr).contains("release"));
    let dev = repo()
        .join("keys/dev/dev.key")
        .to_str()
        .unwrap()
        .to_string();
    let r = build(
        "true",
        &images,
        &out,
        &[
            ("TVBENCH_RELEASE", "1"),
            ("TVBENCH_RAUC_KEY", &dev),
            ("TVBENCH_RAUC_CERT", &dev),
        ],
    );
    assert!(!r.status.success());
    assert!(String::from_utf8_lossy(&r.stderr).contains("development key"));
}

#[test]
fn the_repository_holds_no_production_key() {
    let dev = fs::read_to_string(repo().join("keys/dev/dev.crt")).unwrap();
    assert!(dev.contains("BEGIN CERTIFICATE"));
    let listing: Vec<_> = fs::read_dir(repo().join("keys"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(listing.len(), 1);
}
