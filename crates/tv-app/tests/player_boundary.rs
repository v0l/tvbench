use std::path::{Path, PathBuf};

const PLAYER_FILES: &[&str] = &["src/lumina_player.rs", "src/player.rs", "src/playback.rs"];
const PLAYER_SETUP: &str = "use_lumina";
const FAKE_PLAYERS: &[&str] = &["FakePlayer", "SharedFake", "Broken"];
const PLATFORM_PLAYERS: &[&str] = &[];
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
    "presented_player",
    "video_feed",
    "audio_plan",
    "media_policy",
];
const OWNED_DEPENDENCIES: &[&str] = &["lumina_video_core", "hwmedia", "glass_bench"];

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
fn every_place_that_sets_the_player_up_does_it_without_a_platform_switch() {
    let mut files = Vec::new();
    rust_files(&crate_dir().join("src"), &mut files);
    let mut sites = 0;
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (n, line) in lines.iter().enumerate() {
            if !line.contains(PLAYER_SETUP) {
                continue;
            }
            sites += 1;
            let mut k = n;
            let mut guard = None;
            while k > 0 {
                k -= 1;
                let above = lines[k].trim();
                if above.is_empty() || above.starts_with('}') {
                    break;
                }
                if above.starts_with("#[cfg")
                    && (above.contains("target_os") || above.contains("feature"))
                {
                    guard = Some(above.to_string());
                    break;
                }
                if above.ends_with(';') {
                    break;
                }
            }
            assert!(
                guard.is_none(),
                "{}:{}: the player is set up behind {}; it is one call on every OS",
                file.display(),
                n + 1,
                guard.unwrap_or_default()
            );
        }
    }
    assert!(
        sites >= 5,
        "the player set up call sites were not found ({sites})"
    );
    let lib = std::fs::read_to_string(crate_dir().join("src/lib.rs")).unwrap();
    let lines: Vec<&str> = lib.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.trim() == "pub mod lumina_player;")
        .expect("the player module is declared");
    assert!(
        at == 0 || !lines[at - 1].trim_start().starts_with("#[cfg") && !lines[at - 1].contains(')'),
        "the player module is behind a switch: {}",
        lines[at - 1]
    );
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

fn imported_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("use ") {
        let before_pub = rest[..at].trim_end().ends_with("pub");
        let line_start = rest[..at].rfind('\n').map_or(0, |i| i + 1);
        let lead = rest[line_start..at].trim();
        let after = &rest[at + 4..];
        let end = after.find(';').unwrap_or(after.len());
        let path = &after[..end];
        rest = &after[end..];
        if before_pub || !lead.is_empty() {
            continue;
        }
        if !OWNED_DEPENDENCIES
            .iter()
            .any(|d| path.trim_start().starts_with(d))
        {
            continue;
        }
        for piece in path.split([',', '{', '}']) {
            let piece = piece.trim();
            let name = piece
                .rsplit(" as ")
                .next()
                .unwrap_or(piece)
                .rsplit("::")
                .next()
                .unwrap_or(piece)
                .trim();
            if !name.is_empty() && name != "self" && name != "*" {
                names.push(name.to_string());
            }
        }
    }
    names
}

#[test]
fn no_crate_re_exports_a_dependency_we_own() {
    let crates = crate_dir().parent().unwrap().to_path_buf();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap().flatten() {
        let src = entry.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    assert!(files.len() > 100, "the workspace sources were not found");
    let mut found = Vec::new();
    let mut owned: Vec<(String, Vec<String>)> = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
        let production = text.split("#[cfg(test)]").next().unwrap_or("");
        owned.push((stem, imported_names(production)));
    }
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix("pub use ") else {
                continue;
            };
            let direct = OWNED_DEPENDENCIES
                .iter()
                .any(|d| rest.starts_with(d) || rest.starts_with(&format!("::{d}")));
            let module = rest.split("::").next().unwrap_or("");
            let through_a_module = owned.iter().any(|(stem, names)| {
                stem == module
                    && rest
                        .trim_end_matches(';')
                        .split([',', '{', '}', ':'])
                        .any(|piece| names.iter().any(|n| n == piece.trim()))
            });
            if direct || through_a_module {
                found.push(format!(
                    "{}:{}: {line}",
                    file.strip_prefix(&crates).unwrap().display(),
                    n + 1
                ));
            }
        }
    }
    assert!(
        found.is_empty(),
        "name the dependency where it is used instead of re-exporting it:\n{}",
        found.join("\n")
    );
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
