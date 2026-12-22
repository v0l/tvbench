use std::path::{Path, PathBuf};

const PLAYER_FILES: &[&str] = &["src/lumina_player.rs", "src/player.rs", "src/playback.rs"];
const FAKE_PLAYERS: &[&str] = &["FakePlayer", "SharedFake", "Broken"];
const PLATFORM_PLAYERS: &[&str] = &["PresentedPlayer"];
const MOVED_TO_LUMINA: &[&str] = &[
    "decoder_probe",
    "colour_probe",
    "scan_probe",
    "soft_nv12",
    "radio_player",
    "stream_tap",
    "audio_probe",
    "av_offset",
    "lumina_deint",
    "deinterlace.rs",
    "pw_xruns",
];

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn player_code_has_no_platform_switch() {
    for file in PLAYER_FILES {
        let text = std::fs::read_to_string(crate_dir().join(file)).unwrap();
        for (n, line) in text.lines().enumerate() {
            let platform = line.contains("target_os")
                || line.contains("feature = \"webos\"")
                || line.contains("feature = \"android\"")
                || line.contains("feature = \"ios\"")
                || line.contains("feature = \"desktop\"");
            assert!(
                !(line.trim_start().starts_with("#[cfg") && platform)
                    && !line.contains("cfg!(target_os"),
                "{file}:{}: a platform switch in player code; the OS difference belongs in lumina: {line}",
                n + 1
            );
        }
    }
}

#[test]
fn there_is_one_real_player_and_it_is_the_lumina_adapter() {
    let mut files = Vec::new();
    rust_files(&crate_dir().join("src"), &mut files);
    let mut real = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for line in text.lines() {
            let Some(rest) = line.trim().strip_prefix("impl Player for ") else {
                continue;
            };
            let name = rest.trim_end_matches(" {").trim().to_string();
            if !FAKE_PLAYERS.contains(&name.as_str()) {
                real.push(name);
            }
        }
    }
    real.sort();
    let mut expected = vec!["LuminaPlayer".to_string()];
    expected.extend(PLATFORM_PLAYERS.iter().map(|s| s.to_string()));
    expected.sort();
    assert_eq!(real, expected, "a second real player appeared in tvbench");
}

#[test]
fn nothing_that_moved_to_lumina_comes_back() {
    let mut files = Vec::new();
    rust_files(&crate_dir().join("src"), &mut files);
    for name in MOVED_TO_LUMINA {
        let back = files.iter().any(|f| {
            f.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == *name || n == format!("{name}.rs"))
        });
        assert!(!back, "{name} is lumina's, it came back into tvbench");
    }
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        assert!(
            !text.contains("ffmpeg_next") && !text.contains("ffmpeg::"),
            "{} decodes or probes media with FFmpeg; that is lumina's job",
            file.display()
        );
    }
}
