use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const WINDOW: usize = 12;
const DEFAULT_ISSUE: &str = "2423";

struct Source {
    path: String,
    lines: Vec<(usize, u64)>,
    fns: Vec<(usize, String, bool)>,
}

fn normalise(line: &str) -> Option<String> {
    let mut code = line;
    if let Some(i) = code.find("//")
        && !code[..i].contains('"')
    {
        code = &code[..i];
    }
    let t = code.trim();
    if t.is_empty()
        || t.chars().all(|c| "{}()[];,| ".contains(c))
        || t.starts_with("use ")
        || t.starts_with("pub use ")
        || t.starts_with("mod ")
        || t.starts_with("pub mod ")
        || t.starts_with("#[")
        || t.starts_with("#![")
    {
        return None;
    }
    let mut out = String::new();
    let mut prev_space = false;
    let mut chars = t.chars().peekable();
    let mut prev_ident = false;
    while let Some(c) = chars.next() {
        if c == '"' {
            while let Some(d) = chars.next() {
                if d == '\\' {
                    chars.next();
                } else if d == '"' {
                    break;
                }
            }
            out.push('S');
            prev_ident = false;
            prev_space = false;
        } else if c.is_ascii_digit() && !prev_ident {
            while chars
                .peek()
                .is_some_and(|d| d.is_ascii_alphanumeric() || *d == '.' || *d == '_')
            {
                chars.next();
            }
            out.push('N');
            prev_space = false;
        } else if c.is_whitespace() {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
            prev_ident = false;
        } else {
            prev_ident = c.is_alphanumeric() || c == '_';
            prev_space = false;
            out.push(c);
        }
    }
    Some(out)
}

fn hash_of<T: Hash>(v: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

fn fn_name(line: &str) -> Option<String> {
    let t = line.trim_start();
    let t = t.strip_prefix("pub(super) ").or_else(|| t.strip_prefix("pub(crate) ")).or_else(|| t.strip_prefix("pub ")).unwrap_or(t);
    let t = t.strip_prefix("const ").unwrap_or(t);
    let t = t.strip_prefix("fn ")?;
    let name: String = t.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    (!name.is_empty()).then_some(name)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

fn load(root: &Path) -> Vec<Source> {
    let mut files = Vec::new();
    let mut crates: Vec<_> = fs::read_dir(root.join("crates")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    crates.sort();
    for c in crates {
        walk(&c.join("src"), &mut files);
    }
    files
        .into_iter()
        .filter_map(|p| {
            let text = fs::read_to_string(&p).ok()?;
            let rel = p.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
            let mut lines = Vec::new();
            let mut fns = Vec::new();
            let mut in_tests = false;
            for (i, l) in text.lines().enumerate() {
                if l.trim() == "#[cfg(test)]" {
                    in_tests = true;
                }
                if in_tests {
                    continue;
                }
                if let Some(n) = fn_name(l) {
                    fns.push((i + 1, n, !l.starts_with(char::is_whitespace)));
                }
                if let Some(n) = normalise(l) {
                    lines.push((i + 1, hash_of(&n)));
                }
            }
            Some(Source { path: rel, lines, fns })
        })
        .collect()
}

struct Block {
    a: usize,
    b: usize,
    a_line: usize,
    b_line: usize,
    len: usize,
}

type Pairs = BTreeMap<(usize, usize), Vec<(usize, usize)>>;

fn clone_pairs(srcs: &[Source]) -> Pairs {
    let mut windows: HashMap<u64, Vec<(usize, usize)>> = HashMap::new();
    for (fi, s) in srcs.iter().enumerate() {
        if s.lines.len() < WINDOW {
            continue;
        }
        for i in 0..=s.lines.len() - WINDOW {
            let hs: Vec<u64> = s.lines[i..i + WINDOW].iter().map(|l| l.1).collect();
            if hs.iter().collect::<BTreeSet<_>>().len() < 4 {
                continue;
            }
            windows.entry(hash_of(&hs)).or_default().push((fi, i));
        }
    }
    let mut pairs: Pairs = BTreeMap::new();
    for occ in windows.values() {
        for x in 0..occ.len() {
            for y in x + 1..occ.len() {
                let (fa, ia) = occ[x];
                let (fb, ib) = occ[y];
                if fa == fb {
                    continue;
                }
                let (k, v) = if fa < fb { ((fa, fb), (ia, ib)) } else { ((fb, fa), (ib, ia)) };
                pairs.entry(k).or_default().push(v);
            }
        }
    }
    pairs
}

fn blocks(srcs: &[Source], pairs: &Pairs) -> Vec<Block> {
    let mut out = Vec::new();
    for (&(a, b), starts) in pairs {
        let mut by_diag: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
        for &(ia, ib) in starts {
            by_diag.entry(ia as i64 - ib as i64).or_default().push(ia);
        }
        for (diag, mut v) in by_diag {
            v.sort();
            v.dedup();
            let mut i = 0;
            while i < v.len() {
                let mut j = i;
                while j + 1 < v.len() && v[j + 1] == v[j] + 1 {
                    j += 1;
                }
                let ia = v[i];
                let ib = (ia as i64 - diag) as usize;
                out.push(Block {
                    a,
                    b,
                    a_line: srcs[a].lines[ia].0,
                    b_line: srcs[b].lines[ib].0,
                    len: v[j] - v[i] + WINDOW,
                });
                i = j + 1;
            }
        }
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.len));
    out
}

fn pair_totals(srcs: &[Source], pairs: &Pairs) -> BTreeMap<(String, String), usize> {
    let mut out = BTreeMap::new();
    for (&(a, b), starts) in pairs {
        let mut covered = BTreeSet::new();
        for &(ia, _) in starts {
            for k in ia..ia + WINDOW {
                covered.insert(k);
            }
        }
        out.insert((srcs[a].path.clone(), srcs[b].path.clone()), covered.len());
    }
    out
}

struct Roles {
    rows: Vec<(String, Vec<String>)>,
}

fn load_roles(path: &Path) -> Roles {
    let text = fs::read_to_string(path).unwrap_or_default();
    let rows = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut it = l.split_whitespace();
            let prefix = it.next().unwrap_or("").to_string();
            (prefix, it.map(str::to_string).collect())
        })
        .collect();
    Roles { rows }
}

fn role_members(srcs: &[Source], roles: &Roles) -> BTreeSet<(String, String, String)> {
    let mut out = BTreeSet::new();
    for s in srcs {
        for (_, name, _) in &s.fns {
            for (prefix, owners) in &roles.rows {
                if name.starts_with(prefix.as_str()) && !owners.contains(&s.path) {
                    out.insert((prefix.clone(), s.path.clone(), name.clone()));
                }
            }
        }
    }
    out
}

fn shadowed(srcs: &[Source], glass: &Path) -> BTreeSet<(String, String)> {
    let mut exported = BTreeMap::new();
    let mut files = Vec::new();
    walk(glass, &mut files);
    for f in files {
        let Ok(t) = fs::read_to_string(&f) else { continue };
        let rel = f.strip_prefix(glass).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        for l in t.lines() {
            let l = l.trim_end();
            if let Some(rest) = l.strip_prefix("pub fn ") {
                let n: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if n.len() >= 10 && n.contains('_') {
                    exported.insert(n, rel.clone());
                }
            }
        }
    }
    let mut out = BTreeSet::new();
    for s in srcs {
        for (_, n, top) in &s.fns {
            if *top && exported.contains_key(n) {
                out.insert((s.path.clone(), n.clone()));
            }
        }
    }
    out
}

fn read_baseline(path: &Path) -> (BTreeMap<String, (usize, String)>, BTreeMap<String, String>) {
    let mut clones = BTreeMap::new();
    let mut names = BTreeMap::new();
    for l in fs::read_to_string(path).unwrap_or_default().lines() {
        let f: Vec<&str> = l.split('\t').collect();
        match f.first().copied() {
            Some("clone") if f.len() >= 5 => {
                clones.insert(format!("{}\t{}", f[1], f[2]), (f[3].parse().unwrap_or(0), f[4].to_string()));
            }
            Some("name") if f.len() >= 4 => {
                names.insert(format!("{}\t{}\t{}", f[1], f[2], f[3]), f.get(4).unwrap_or(&DEFAULT_ISSUE).to_string());
            }
            _ => {}
        }
    }
    (clones, names)
}

fn write_baseline(
    path: &Path,
    clones: &BTreeMap<String, (usize, String)>,
    names: &BTreeMap<String, String>,
) {
    let mut s = String::new();
    for (k, (n, issue)) in clones {
        s.push_str(&format!("clone\t{k}\t{n}\t{issue}\n"));
    }
    for (k, issue) in names {
        s.push_str(&format!("name\t{k}\t{issue}\n"));
    }
    fs::write(path, s).expect("write baseline");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("check");
    let root = PathBuf::from(std::env::var("DUPCHECK_ROOT").unwrap_or_else(|_| ".".into()));
    let dir = root.join("scripts/duplicates");
    let baseline_path = dir.join("baseline.txt");
    let srcs = load(&root);
    let pairs = clone_pairs(&srcs);
    let totals = pair_totals(&srcs, &pairs);
    let roles = load_roles(&dir.join("roles.txt"));
    let members = role_members(&srcs, &roles);
    let glass = std::env::var("DUPCHECK_GLASS").ok().map(PathBuf::from);
    let shadows = glass.as_deref().map(|g| shadowed(&srcs, g)).unwrap_or_default();

    let mut cur_clones: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for ((a, b), n) in &totals {
        cur_clones.insert(format!("{a}\t{b}"), (*n, DEFAULT_ISSUE.to_string()));
    }
    let mut cur_names: BTreeMap<String, String> = BTreeMap::new();
    for (p, f, n) in &members {
        cur_names.insert(format!("{p}\t{f}\t{n}"), DEFAULT_ISSUE.to_string());
    }
    for (f, n) in &shadows {
        cur_names.insert(format!("glass_bench\t{f}\t{n}"), DEFAULT_ISSUE.to_string());
    }

    match cmd {
        "report" => {
            let top: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20);
            for b in blocks(&srcs, &pairs).iter().take(top) {
                println!("{:4} lines  {}:{}  {}:{}", b.len, srcs[b.a].path, b.a_line, srcs[b.b].path, b.b_line);
            }
            println!("pairs {} clone lines {} role members {}", cur_clones.len(), cur_clones.values().map(|v| v.0).sum::<usize>(), cur_names.len());
            ExitCode::SUCCESS
        }
        "init" => {
            write_baseline(&baseline_path, &cur_clones, &cur_names);
            println!("dupcheck: baseline written, {} clone pairs, {} role members", cur_clones.len(), cur_names.len());
            ExitCode::SUCCESS
        }
        "shrink" => {
            let (mut c, mut n) = read_baseline(&baseline_path);
            c.retain(|k, _| cur_clones.contains_key(k));
            for (k, v) in c.iter_mut() {
                v.0 = v.0.min(cur_clones[k].0);
            }
            n.retain(|k, _| cur_names.contains_key(k));
            write_baseline(&baseline_path, &c, &n);
            println!("dupcheck: baseline shrunk to {} clone pairs, {} role members", c.len(), n.len());
            ExitCode::SUCCESS
        }
        _ => {
            let changed: Option<BTreeSet<String>> = (args.first().map(String::as_str) == Some("--changed"))
                .then(|| args[1..].iter().cloned().collect());
            let touched = |paths: &[&str]| changed.as_ref().is_none_or(|c| paths.iter().any(|p| c.contains(*p)));
            let (base_clones, base_names) = read_baseline(&baseline_path);
            let mut fail = false;
            for (k, (n, _)) in &cur_clones {
                let mut it = k.split('\t');
                let (a, b) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
                if !touched(&[a, b]) {
                    continue;
                }
                match base_clones.get(k) {
                    None => {
                        eprintln!("dupcheck: new clone, {n} similar lines shared by {a} and {b}: use the one definition");
                        fail = true;
                    }
                    Some((old, _)) if n > old => {
                        eprintln!("dupcheck: clone grew from {old} to {n} lines between {a} and {b}: use the one definition");
                        fail = true;
                    }
                    _ => {}
                }
            }
            for k in cur_names.keys() {
                let mut it = k.split('\t');
                let (p, f, n) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().unwrap_or(""));
                if !touched(&[f]) {
                    continue;
                }
                if !base_names.contains_key(k) {
                    if p == "glass_bench" {
                        eprintln!("dupcheck: {f} defines fn {n} which glass_bench already exports: use it");
                    } else {
                        eprintln!("dupcheck: {f} defines fn {n} in the role {p}*, which has one owner: use it");
                    }
                    fail = true;
                }
            }
            if changed.is_none() {
                let stale = base_clones.keys().filter(|k| !cur_clones.contains_key(*k)).count()
                    + base_clones.iter().filter(|(k, v)| cur_clones.get(*k).is_some_and(|c| c.0 < v.0)).count()
                    + base_names.keys().filter(|k| !cur_names.contains_key(*k)).count();
                if stale > 0 {
                    println!("dupcheck: {stale} baseline entries shrank or were deleted: run scripts/check-duplicates.sh --shrink and commit it");
                }
            }
            if fail {
                eprintln!("dupcheck: failed. Delete the copy and use the existing one; the baseline may only shrink");
                ExitCode::FAILURE
            } else {
                println!("dupcheck: ok ({} clone pairs, {} role members in the baseline)", base_clones.len(), base_names.len());
                ExitCode::SUCCESS
            }
        }
    }
}
