use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dupcheck-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("scripts/duplicates")).unwrap();
    fs::create_dir_all(dir.join("crates/app/src")).unwrap();
    fs::write(
        dir.join("scripts/duplicates/roles.txt"),
        "paint_row crates/app/src/ui.rs\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/app/src/ui.rs"),
        "pub fn paint_row(p: u32) -> u32 {\n    p + 1\n}\n",
    )
    .unwrap();
    dir
}

fn body(tag: &str) -> String {
    let mut s = format!("pub fn {tag}(a: &mut Vec<u32>) {{\n");
    for i in 0..15 {
        s.push_str(&format!("    a.push(a.len() as u32 * {} + a[0]);\n", i + 3));
        s.push_str(&format!("    let v{i} = a.iter().sum::<u32>() + {i};\n"));
        s.push_str(&format!("    a.push(v{i});\n"));
    }
    s.push_str("}\n");
    s
}

fn run(root: &Path, glass: Option<&Path>, arg: &str) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dupcheck"));
    c.arg(arg).env("DUPCHECK_ROOT", root);
    if let Some(g) = glass {
        c.env("DUPCHECK_GLASS", g);
    } else {
        c.env_remove("DUPCHECK_GLASS");
    }
    c.output().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn a_clean_tree_passes_with_an_empty_baseline() {
    let d = fixture("clean");
    assert!(run(&d, None, "init").status.success());
    assert!(run(&d, None, "check").status.success());
}

#[test]
fn a_new_fifteen_line_clone_fails() {
    let d = fixture("clone");
    fs::write(d.join("crates/app/src/a.rs"), body("first")).unwrap();
    assert!(run(&d, None, "init").status.success());
    assert!(run(&d, None, "check").status.success());
    fs::write(d.join("crates/app/src/b.rs"), body("second")).unwrap();
    let o = run(&d, None, "check");
    assert!(!o.status.success());
    assert!(stderr(&o).contains("new clone"), "{}", stderr(&o));
}

#[test]
fn a_baselined_clone_that_grows_fails() {
    let d = fixture("grow");
    fs::write(d.join("crates/app/src/a.rs"), body("first")).unwrap();
    fs::write(d.join("crates/app/src/b.rs"), body("second")).unwrap();
    assert!(run(&d, None, "init").status.success());
    assert!(run(&d, None, "check").status.success());
    let longer = format!("{}{}", body("first"), body("more"));
    fs::write(d.join("crates/app/src/a.rs"), &longer).unwrap();
    fs::write(d.join("crates/app/src/b.rs"), longer.replace("first", "second")).unwrap();
    let o = run(&d, None, "check");
    assert!(!o.status.success());
    assert!(stderr(&o).contains("grew"), "{}", stderr(&o));
}

#[test]
fn a_function_in_a_role_outside_its_owner_fails() {
    let d = fixture("role");
    assert!(run(&d, None, "init").status.success());
    fs::write(
        d.join("crates/app/src/other.rs"),
        "pub fn paint_row_x(p: u32) -> u32 {\n    p\n}\n",
    )
    .unwrap();
    let o = run(&d, None, "check");
    assert!(!o.status.success());
    assert!(stderr(&o).contains("paint_row"), "{}", stderr(&o));
}

#[test]
fn a_function_that_shadows_a_glass_bench_export_fails() {
    let d = fixture("glass");
    let glass = d.join("glass");
    fs::create_dir_all(&glass).unwrap();
    fs::write(glass.join("lib.rs"), "pub fn skeleton_column(n: u32) -> u32 {\n    n\n}\n").unwrap();
    assert!(run(&d, Some(&glass), "init").status.success());
    fs::write(
        d.join("crates/app/src/mine.rs"),
        "pub fn skeleton_column(n: u32) -> u32 {\n    n + 1\n}\n",
    )
    .unwrap();
    let o = run(&d, Some(&glass), "check");
    assert!(!o.status.success());
    assert!(stderr(&o).contains("glass_bench"), "{}", stderr(&o));
}

#[test]
fn changed_mode_only_looks_at_the_named_files() {
    let d = fixture("changed");
    assert!(run(&d, None, "init").status.success());
    fs::write(
        d.join("crates/app/src/other.rs"),
        "pub fn paint_row_x(p: u32) -> u32 {\n    p\n}\n",
    )
    .unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_dupcheck"));
    c.args(["--changed", "crates/app/src/ui.rs"]).env("DUPCHECK_ROOT", &d);
    assert!(c.output().unwrap().status.success());
    let mut c = Command::new(env!("CARGO_BIN_EXE_dupcheck"));
    c.args(["--changed", "crates/app/src/other.rs"]).env("DUPCHECK_ROOT", &d);
    assert!(!c.output().unwrap().status.success());
}
