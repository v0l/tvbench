use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tv_providers::mdns::SERVICES;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn service_types_in(text: &str) -> BTreeSet<String> {
    let bytes = text.as_bytes();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < bytes.len() && bytes[j] != b'"' {
            if bytes[j] == b'\\' {
                j += 1;
            }
            j += 1;
        }
        if j >= bytes.len() {
            break;
        }
        let s = &text[i + 1..j];
        if let Some(name) = kind_of(s) {
            out.insert(name);
        }
        i = j + 1;
    }
    out
}

fn kind_of(s: &str) -> Option<String> {
    let t = s
        .strip_suffix(".local.")
        .or_else(|| s.strip_suffix(".local"))
        .unwrap_or(s);
    let (name, proto) = t.rsplit_once('.')?;
    if proto != "_tcp" && proto != "_udp" {
        return None;
    }
    let strip = name.strip_prefix('_')?;
    if strip.is_empty()
        || strip.contains('.')
        || !strip.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return None;
    }
    Some(format!("{name}.{proto}"))
}

fn browser_service() -> String {
    let src = root().join("crates/tv-app/Cargo.toml");
    let text = std::fs::read_to_string(src).unwrap();
    let rev = text
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix(
                    "sharebench = { git = \"https://github.com/v0l/sharebench\", rev = \"",
                )
                .map(|r| r.trim_end_matches("\" }").to_string())
        })
        .expect("the sharebench pin");
    let cargo = std::env::var("CARGO_HOME")
        .unwrap_or_else(|_| std::env::var("HOME").unwrap_or_default() + "/.cargo");
    let checkouts = PathBuf::from(cargo).join("git/checkouts");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&checkouts)
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    dirs.sort();
    for d in dirs {
        if !d
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("sharebench")
        {
            continue;
        }
        let at = d.join(&rev[..7]).join("crates/sharebench/src/discovery.rs");
        if let Ok(text) = std::fs::read_to_string(at) {
            let found = service_types_in(&text);
            assert_eq!(found.len(), 1, "sharebench discovery.rs");
            return found.into_iter().next().unwrap();
        }
    }
    panic!("sharebench {rev} checkout not found beside the cargo registry");
}

fn plist_bonjour() -> BTreeSet<String> {
    let text = std::fs::read_to_string(root().join("ios/Info.plist")).unwrap();
    let mut lines = text
        .lines()
        .skip_while(|l| !l.contains("<key>NSBonjourServices</key>"));
    lines.next();
    lines
        .skip_while(|l| !l.contains("<array>"))
        .take_while(|l| !l.contains("</array>"))
        .filter_map(|l| {
            l.trim()
                .strip_prefix("<string>")
                .and_then(|s| s.strip_suffix("</string>"))
                .map(str::to_string)
        })
        .collect()
}

#[test]
fn the_plist_lists_every_mdns_service_the_apps_browse_or_advertise() {
    let mut found: BTreeSet<String> = SERVICES.iter().filter_map(|s| kind_of(s)).collect();
    found.insert(browser_service());
    for krate in ["tv-app", "tv-providers", "tv-core", "tv-android"] {
        let mut files = Vec::new();
        rust_files(&root().join("crates").join(krate).join("src"), &mut files);
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            for s in service_types_in(&text) {
                found.insert(s);
            }
        }
    }
    let plist = plist_bonjour();
    let missing: Vec<&String> = found.difference(&plist).collect();
    assert!(
        missing.is_empty(),
        "ios/Info.plist NSBonjourServices does not list: {missing:?}"
    );
    let stale: Vec<&String> = plist.difference(&found).collect();
    assert!(
        stale.is_empty(),
        "ios/Info.plist NSBonjourServices lists services no code browses or advertises: {stale:?}"
    );
}
