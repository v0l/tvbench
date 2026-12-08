use std::path::Path;

const BANNED: [&str; 5] = ["tv_core", "tv-core", "MediaItem", "Jellyfin", "tvbench"];

fn walk(dir: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            walk(&p, out);
            continue;
        }
        if p.ends_with("no_tvbench.rs") {
            continue;
        }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(ext, "rs" | "toml" | "wgsl" | "md") {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        for (n, line) in text.lines().enumerate() {
            for b in BANNED {
                if line.contains(b) {
                    out.push(format!("{}:{}: {b}", p.display(), n + 1));
                }
            }
        }
    }
}

#[test]
fn nothing_under_glass_names_tvbench() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut hits = Vec::new();
    walk(&root, &mut hits);
    assert!(hits.is_empty(), "{}", hits.join("\n"));
}
