use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn manifests(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name == "target" || name == ".git" || name == "out" {
            continue;
        }
        if path.is_dir() {
            manifests(&path, out);
        } else if name == "Cargo.toml" {
            out.push(path);
        }
    }
}

#[test]
fn tvbench_has_no_glass_directory() {
    assert!(!root().join("glass").exists());
}

#[test]
fn no_manifest_points_at_a_glass_path() {
    let mut all = Vec::new();
    manifests(&root(), &mut all);
    assert!(!all.is_empty());
    for manifest in all {
        let text = std::fs::read_to_string(&manifest).unwrap();
        for line in text.lines() {
            let path_dep = line.contains("path") && line.contains("glass");
            assert!(!path_dep, "{}: {line}", manifest.display());
        }
    }
}

#[test]
fn glass_packages_come_from_the_git_source() {
    let cargo = std::env::var("CARGO").unwrap_or("cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked", "--offline"])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages = meta["packages"].as_array().unwrap();
    for name in ["glass_bench_core", "glass_bench_render", "glass_bench_ui"] {
        let found: Vec<_> = packages.iter().filter(|p| p["name"] == name).collect();
        assert_eq!(found.len(), 1, "{name} must resolve exactly once");
        let source = found[0]["source"].as_str().unwrap_or("");
        assert!(
            source.starts_with("git+https://github.com/v0l/glass_bench"),
            "{name} comes from {source:?}"
        );
    }
}
