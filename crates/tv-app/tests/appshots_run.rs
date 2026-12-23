use std::path::Path;
use std::process::Command;

#[test]
fn appshots_walks_every_screen_and_writes_all_stills() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path();
    let status = Command::new(env!("CARGO_BIN_EXE_appshots"))
        .arg(out)
        .arg("320x240")
        .status()
        .unwrap();
    assert!(status.success(), "appshots exited with {status}");
    for name in [
        "settings_320x240.png",
        "settings_high_contrast_320x240.png",
        "home_high_contrast_320x240.png",
        "screensaver_320x240.png",
        "now_playing_320x240.png",
        "home_no_sources_320x240.png",
    ] {
        assert!(Path::new(out).join(name).exists(), "{name} missing");
    }
}
