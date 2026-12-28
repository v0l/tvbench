use std::path::{Path, PathBuf};

const COMPUTED: &[(&str, &str)] = &[
    ("art.rs", "Color::new(accent[0], accent[1], accent[2], 1.0)"),
    ("art.rs", "Color::new(a[0], a[1], a[2], 1.0)"),
    ("art.rs", "Color::new(b[0], b[1], b[2], 1.0)"),
    ("textures.rs", "Color::new(a[0], a[1], a[2], 1.0)"),
    ("live_paint.rs", "Color::new(r + m, g + m, b + m, 1.0)"),
];

const THEME_MODULE: &str = "theme.rs";

const LITERALS: &[&str] = &[
    "Color::new(",
    "Color::hex(",
    "Color::from_rgba8(",
    "Color::WHITE",
    "Color::BLACK",
    "Color::TRANSPARENT",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn code_before_tests(text: &str) -> &str {
    match text.find("#[cfg(test)]") {
        Some(i) => &text[..i],
        None => text,
    }
}

fn hex_colour_const(line: &str) -> bool {
    let Some(at) = line.find(": u32 = 0x") else {
        return false;
    };
    let digits: String = line[at + 10..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    digits.len() == 6
}

pub fn colour_literals(src: &Path) -> Vec<String> {
    let mut files = Vec::new();
    rust_files(src, &mut files);
    let mut found = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == THEME_MODULE {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        for (n, line) in code_before_tests(&text).lines().enumerate() {
            let line = line.trim();
            if line.contains("wgpu::Color") {
                continue;
            }
            let literal = LITERALS.iter().any(|l| line.contains(l));
            let computed = COMPUTED
                .iter()
                .any(|(file, code)| *file == rel && line.contains(code));
            if (literal && !computed) || hex_colour_const(line) {
                found.push(format!("{rel}:{}: {line}", n + 1));
            }
        }
    }
    found
}

#[test]
fn tv_app_source_has_no_colour_literals_outside_the_theme_module() {
    let src = std::env::var_os("COLOUR_SCAN_SRC")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    let found = colour_literals(&src);
    assert!(
        found.is_empty(),
        "colour literals in tv-app src, name them in theme.rs and read them through theme::Hue:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_colour_scan_catches_each_literal_form_and_skips_test_code() {
    let dir = tempfile::tempdir().unwrap();
    let body = [
        "fn a() { let c = Color::new(1.0, 0.0, 0.0, 1.0); }",
        "fn b() { let c = Color::hex(0x112233); }",
        "fn c() { let c = Color::WHITE.alpha(0.5); }",
        "const ERROR: u32 = 0xff9a8a;",
        "fn d() { let c = glass_bench_core::geom::Color::BLACK; }",
        "fn e() { wgpu::Color::BLACK; }",
        "const SDL_QUIT: u32 = 0x100;",
        "#[cfg(test)]",
        "mod tests { fn f() { Color::hex(0x000000); } }",
    ]
    .join("\n");
    std::fs::write(dir.path().join("demo.rs"), body).unwrap();
    let found = colour_literals(dir.path());
    assert_eq!(found.len(), 5, "{found:#?}");
}
