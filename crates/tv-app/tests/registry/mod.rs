#![allow(dead_code)]

use std::collections::BTreeSet;
use std::fmt::Debug;

pub fn assert_covered<M: Debug + Ord + Clone>(
    registry: &str,
    members: impl IntoIterator<Item = M>,
    covered: impl IntoIterator<Item = M>,
) -> usize {
    let members: BTreeSet<M> = members.into_iter().collect();
    let covered: BTreeSet<M> = covered.into_iter().collect();
    let missing: Vec<&M> = members.difference(&covered).collect();
    let stale: Vec<&M> = covered.difference(&members).collect();
    assert!(
        missing.is_empty(),
        "{registry}: {} of {} members have no check: {missing:?}",
        missing.len(),
        members.len()
    );
    assert!(
        stale.is_empty(),
        "{registry}: checks for members that no longer exist: {stale:?}"
    );
    members.len()
}

pub fn assert_present<M: Debug + Ord + Clone>(
    registry: &str,
    members: impl IntoIterator<Item = M>,
    have: impl IntoIterator<Item = M>,
) -> usize {
    let members: BTreeSet<M> = members.into_iter().collect();
    let have: BTreeSet<M> = have.into_iter().collect();
    let missing: Vec<&M> = members.difference(&have).collect();
    assert!(
        missing.is_empty(),
        "{registry}: {} of {} members have no check: {missing:?}",
        missing.len(),
        members.len()
    );
    members.len()
}

pub fn assert_covered_by_tests<M: Debug + Ord + Clone>(
    registry: &str,
    members: impl IntoIterator<Item = M>,
    table: &[(M, &str)],
    test_source: &str,
) -> usize {
    for (m, test) in table {
        assert!(
            test_source.contains(&format!("fn {test}(")),
            "{registry}: {m:?} names the test {test}, which does not exist"
        );
    }
    assert_covered(registry, members, table.iter().map(|(m, _)| m.clone()))
}

pub fn pushed_views() -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&src, &mut files);
    let mut out = BTreeSet::new();
    let app = std::fs::read_to_string(src.join("app.rs")).unwrap();
    let body = app
        .split("pub struct App {")
        .nth(1)
        .and_then(|r| r.split("\n}\n").next())
        .unwrap();
    for l in body.lines() {
        let t = l.trim().trim_end_matches(',');
        let ty = t.split_once(": ").map(|(_, ty)| ty).unwrap_or("");
        let inner = ty
            .strip_prefix("Option<Box<")
            .and_then(|r| r.strip_suffix(">>"))
            .or_else(|| ty.strip_prefix("Vec<").and_then(|r| r.strip_suffix('>')));
        if let Some(name) = inner
            && (name.ends_with("View") || name.ends_with("Flow"))
        {
            out.insert(name.rsplit("::").next().unwrap().to_string());
        }
        if ty == "Playback" {
            out.insert("Playback".to_string());
        }
    }
    for f in &files {
        for l in std::fs::read_to_string(f).unwrap().lines() {
            if let Some(rest) = l.strip_prefix("impl Panel for ") {
                out.insert(rest.trim_end_matches(" {").to_string());
            }
            if l.trim() == "pub panel: Option<Panel>," {
                out.insert("LiveProgrammePanel".to_string());
            }
        }
    }
    out.into_iter().collect()
}
