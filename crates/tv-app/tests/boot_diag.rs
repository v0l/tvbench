#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn helper() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../buildroot/board/tvbench/overlay/usr/libexec/tvbench-boot-diag")
}

fn run(src: &Path, name: &str, boot: &Path) -> std::process::Output {
    let bin = boot.with_file_name("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let sync = bin.join("sync");
    std::fs::write(&sync, "#!/bin/bash\ntouch \"$(dirname \"$0\")/synced\"\n").unwrap();
    std::fs::set_permissions(&sync, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    Command::new("bash")
        .arg(helper())
        .arg(src)
        .arg(name)
        .env("PATH", path)
        .env("TVBENCH_BOOT_DIR", boot)
        .env("TVBENCH_NO_REMOUNT", "1")
        .output()
        .unwrap()
}

#[test]
fn the_shared_helper_copies_a_file_into_the_diag_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let boot = tmp.path().join("boot");
    std::fs::create_dir(&boot).unwrap();
    let src = tmp.path().join("cec.txt");
    std::fs::write(&src, "adapter /dev/cec0\n").unwrap();
    let o = run(&src, "cec.txt", &boot);
    assert!(o.status.success(), "{o:?}");
    assert_eq!(
        std::fs::read_to_string(boot.join("tvbench-diag/cec.txt")).unwrap(),
        "adapter /dev/cec0\n"
    );
    assert!(!boot.join("tvbench-diag/cec.txt.new").exists());
    assert!(
        tmp.path().join("bin/synced").exists(),
        "the copy was not flushed through the test's sync"
    );
}

#[test]
fn a_failed_write_is_reported_on_stderr_and_in_the_exit_status() {
    let tmp = tempfile::tempdir().unwrap();
    let boot = tmp.path().join("boot");
    std::fs::create_dir(&boot).unwrap();
    std::fs::write(boot.join("tvbench-diag"), "a file, not a folder").unwrap();
    let src = tmp.path().join("cec.txt");
    std::fs::write(&src, "x").unwrap();
    let o = run(&src, "cec.txt", &boot);
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("tvbench-boot-diag: cec.txt"), "{err}");

    let missing = run(&src, "cec.txt", &tmp.path().join("nope"));
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("no "));
}
