use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const UPDATE_VAR: &str = "TVBENCH_UPDATE_LICENCES";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn list_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data/third_party_licenses.txt")
}

fn metadata() -> Value {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked", "--offline"])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn shipped_lines(meta: &Value) -> BTreeSet<String> {
    let packages = meta["packages"].as_array().unwrap();
    let nodes = meta["resolve"]["nodes"].as_array().unwrap();
    let id_of = |name: &str| {
        packages
            .iter()
            .find(|p| p["name"] == name && p["source"].is_null())
            .and_then(|p| p["id"].as_str())
            .unwrap()
            .to_string()
    };
    let mut todo = vec![id_of("tv-app")];
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let node = nodes.iter().find(|n| n["id"] == id.as_str()).unwrap();
        for d in node["deps"].as_array().unwrap() {
            let normal = d["dep_kinds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k["kind"].is_null());
            if normal {
                todo.push(d["pkg"].as_str().unwrap().to_string());
            }
        }
    }
    packages
        .iter()
        .filter(|p| seen.contains(p["id"].as_str().unwrap()) && !p["source"].is_null())
        .map(|p| {
            let licence = p["license"]
                .as_str()
                .map(str::to_string)
                .or_else(|| p["license_file"].as_str().map(|f| format!("see {f}")))
                .unwrap_or_else(|| "UNKNOWN".into());
            format!(
                "{} {} {}",
                p["name"].as_str().unwrap(),
                p["version"].as_str().unwrap(),
                licence
            )
        })
        .collect()
}

fn render(lines: &BTreeSet<String>) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(l);
        out.push('\n');
    }
    out
}

#[test]
fn every_shipped_dependency_has_its_licence_in_the_list() {
    let want = shipped_lines(&metadata());
    assert!(want.len() > 100, "{}", want.len());
    if std::env::var(UPDATE_VAR).is_ok() {
        std::fs::write(list_path(), render(&want)).unwrap();
    }
    let have: BTreeSet<String> = std::fs::read_to_string(list_path())
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    let missing: Vec<&String> = want.difference(&have).collect();
    let stale: Vec<&String> = have.difference(&want).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "run with {UPDATE_VAR}=1 to regenerate crates/tv-core/data/third_party_licenses.txt\nmissing: {missing:?}\nstale: {stale:?}"
    );
}

#[test]
fn no_shipped_dependency_is_without_a_licence() {
    let unknown: Vec<String> = shipped_lines(&metadata())
        .into_iter()
        .filter(|l| l.ends_with(" UNKNOWN"))
        .collect();
    assert!(unknown.is_empty(), "{unknown:?}");
}
