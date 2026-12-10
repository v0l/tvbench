use std::collections::BTreeSet;
use std::path::Path;

fn crate_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn listed(manifest: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    for e in std::fs::read_dir(crate_dir().join("tests/groups")).unwrap() {
        let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
        for line in text.lines() {
            if let Some(rest) = line.trim().strip_prefix("#[path = \"../") {
                let name = rest.trim_end_matches("\"]").to_string();
                assert!(seen.insert(name.clone()), "{name} is in two groups");
            }
        }
    }
    for line in manifest.lines() {
        if let Some(rest) = line.trim().strip_prefix("path = \"tests/") {
            let name = rest.trim_end_matches('"').to_string();
            if !name.starts_with("groups/") {
                assert!(
                    seen.insert(name.clone()),
                    "{name} is in a group and is its own target"
                );
            }
        }
    }
    seen
}

#[test]
fn every_test_file_is_in_one_group_or_its_own_target() {
    let manifest = std::fs::read_to_string(crate_dir().join("Cargo.toml")).unwrap();
    assert!(manifest.contains("autotests = false"));
    let seen = listed(&manifest);
    let mut files = BTreeSet::new();
    for e in std::fs::read_dir(crate_dir().join("tests")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "rs") {
            files.insert(p.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    let missing: Vec<_> = files.difference(&seen).collect();
    assert!(missing.is_empty(), "test files in no group: {missing:?}");
    let stale: Vec<_> = seen.difference(&files).collect();
    assert!(
        stale.is_empty(),
        "listed test files that do not exist: {stale:?}"
    );
}
