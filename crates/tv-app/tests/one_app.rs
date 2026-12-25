use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const OWNER_ASKED: &str = "asked for by the owner";

const ALLOWED_SWITCHES: &[(&str, &str, &str)] = &[
    ("tv-app", "default", "the build a plain cargo command makes"),
    (
        "tv-app",
        "os",
        "OS management for the TV box, asked for by the owner",
    ),
    (
        "tv-core",
        "os",
        "OS management for the TV box, asked for by the owner",
    ),
    ("tv-app", "desktop", "window system and graphics setup"),
    ("tv-app", "android", "window system and graphics setup"),
    ("tv-app", "ios", "window system and graphics setup"),
    ("tv-app", "webos", "window system and graphics setup"),
    ("tv-app", "direct-drm", "window system and graphics setup"),
    ("tv-providers", "default", "every source backend on"),
    ("tv-providers", "jellyfin", OWNER_ASKED),
    ("tv-providers", "emby", OWNER_ASKED),
    ("tv-providers", "dlna", OWNER_ASKED),
    ("tv-providers", "iptv", OWNER_ASKED),
    ("tv-providers", "tuner", OWNER_ASKED),
    ("tv-providers", "radio", OWNER_ASKED),
    ("tv-providers", "local-folder", OWNER_ASKED),
    ("tv-providers", "remote", OWNER_ASKED),
    ("tv-providers", "metadata", OWNER_ASKED),
    ("tv-providers", "nostr-live", OWNER_ASKED),
];

const PLATFORM_FEATURES: &[&str] = &["desktop", "android", "ios", "webos", "direct-drm"];

const WINDOW_SETUP_FILES: &[&str] = &[
    "tv-app/src/main.rs",
    "tv-app/src/lib.rs",
    "tv-app/src/window.rs",
    "tv-app/src/direct_run.rs",
    "tv-app/src/direct_display.rs",
    "tv-app/src/drm_device.rs",
    "tv-app/src/present.rs",
    "tv-app/src/splash.rs",
    "tv-app/src/uevent.rs",
    "tv-android/src/lib.rs",
];

const OPEN_SWITCHES_ISSUE: u32 = 3632;
const OPEN_SWITCHES: &[(&str, usize)] = &[
    ("tv-app/src/play_cli.rs", 3),
    ("tv-app/src/setup_boot.rs", 2),
    ("tv-app/src/osk.rs", 1),
    ("tv-app/src/webos_update.rs", 2),
    ("tv-app/src/art_size.rs", 1),
    ("tv-app/src/play_metrics.rs", 2),
    ("tv-app/src/thread_clock.rs", 3),
    ("tv-core/src/audio/host.rs", 2),
    ("tv-providers/src/lan_sweep.rs", 1),
    ("tv-providers/src/tuner/dvb.rs", 2),
    ("tv-providers/src/tuner/provider.rs", 1),
];

const APP_CRATES: &[&str] = &[
    "tv-app",
    "tv-android",
    "tv-core",
    "tv-providers",
    "tv-store",
    "tv-remote",
    "tv-update",
    "tv-report",
];

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .to_path_buf()
}

fn features_of(krate: &str) -> Vec<String> {
    let text = std::fs::read_to_string(crates_dir().join(krate).join("Cargo.toml"))
        .unwrap_or_else(|e| panic!("{krate}/Cargo.toml: {e}"));
    let manifest: toml::Table = text.parse().expect("a manifest");
    manifest
        .get("features")
        .and_then(|f| f.as_table())
        .map(|f| f.keys().cloned().collect())
        .unwrap_or_default()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

fn switches_in(text: &str) -> usize {
    text.lines()
        .filter(|line| {
            line.contains("target_os")
                || PLATFORM_FEATURES
                    .iter()
                    .any(|f| line.contains(&format!("feature = \"{f}\"")))
        })
        .count()
}

fn switches_by_file() -> BTreeMap<String, usize> {
    let root = crates_dir();
    let mut found = BTreeMap::new();
    for krate in APP_CRATES {
        let mut files = Vec::new();
        rust_files(&root.join(krate).join("src"), &mut files);
        for file in files {
            let n = switches_in(&std::fs::read_to_string(&file).unwrap_or_default());
            if n > 0 {
                let name = file
                    .strip_prefix(&root)
                    .expect("under crates")
                    .to_string_lossy()
                    .replace('\\', "/");
                found.insert(name, n);
            }
        }
    }
    found
}

#[test]
fn no_cargo_feature_exists_that_the_owner_did_not_ask_for() {
    let mut unasked = Vec::new();
    for krate in APP_CRATES {
        for feature in features_of(krate) {
            let allowed = ALLOWED_SWITCHES
                .iter()
                .any(|(c, f, _)| c == krate && *f == feature);
            if !allowed {
                unasked.push(format!("{krate}: {feature}"));
            }
        }
    }
    assert!(
        unasked.is_empty(),
        "a cargo feature nobody asked for (see AGENTS.md, Every feature is on every platform): {unasked:?}"
    );
    for (krate, feature, _) in ALLOWED_SWITCHES {
        assert!(
            features_of(krate).iter().any(|f| f == feature),
            "{krate}: {feature} is on the allowed list but no longer exists, remove the entry"
        );
    }
}

#[test]
fn a_platform_switch_appears_only_in_window_setup() {
    let found = switches_by_file();
    let mut new = Vec::new();
    for (file, n) in &found {
        if WINDOW_SETUP_FILES.contains(&file.as_str()) {
            continue;
        }
        match OPEN_SWITCHES.iter().find(|(open, _)| open == file) {
            Some((_, known)) if n <= known => {}
            Some((_, known)) => new.push(format!("{file}: {n} switches, {known} were known")),
            None => new.push(format!("{file}: {n} switches")),
        }
    }
    assert!(
        new.is_empty(),
        "a platform switch outside window setup (see AGENTS.md, Every feature is on every platform). \
         Write one function that answers on every platform, or says why not: {new:?}"
    );
    for (file, known) in OPEN_SWITCHES {
        let now = found.get(*file).copied().unwrap_or(0);
        assert_eq!(
            now, *known,
            "{file} now has {now} switches, issue {OPEN_SWITCHES_ISSUE} listed {known}: lower or remove its entry"
        );
    }
}

#[test]
fn the_rule_catches_a_planted_switch_and_a_planted_feature() {
    assert_eq!(
        switches_in("    #[cfg(feature = \"desktop\")]\n    fn only_here() {}\n"),
        1
    );
    assert_eq!(
        switches_in("#[cfg(target_os = \"android\")]\nmod phone;\n"),
        1
    );
    assert_eq!(
        switches_in("if cfg!(feature = \"webos\") { 1 } else { 2 }\n"),
        1
    );
    assert_eq!(
        switches_in("#[cfg(feature = \"os\")]\npub mod view_power;\n#[cfg(test)]\nmod tests;\n"),
        0,
        "the os feature and test code are not platform switches"
    );
    assert!(
        !ALLOWED_SWITCHES
            .iter()
            .any(|(c, f, _)| *c == "tv-app" && *f == "share"),
        "sharing is part of the app, not a feature"
    );
}

#[test]
fn every_settings_row_and_page_is_built_on_every_platform() {
    let src = crates_dir().join("tv-app/src");
    for file in [
        "settings_registry.rs",
        "view_settings/prefs.rs",
        "view_settings/actions.rs",
        "view_settings/values.rs",
        "panel.rs",
        "clipboard.rs",
        "open_url.rs",
        "audio_control.rs",
        "platform.rs",
        "report_cli.rs",
        "share_cli.rs",
        "view_share.rs",
    ] {
        let text =
            std::fs::read_to_string(src.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(
            switches_in(&text),
            0,
            "{file} decides what a person can see or run and must not switch on the platform"
        );
    }
}
