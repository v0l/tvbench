use std::fmt::Display;

pub fn counted<N: Display + PartialEq + From<u8>>(n: N, one: &str) -> String {
    let s = if n == N::from(1u8) { "" } else { "s" };
    format!("{n} {one}{s}")
}

pub fn counted_as<N: Display + PartialEq + From<u8>>(n: N, one: &str, many: &str) -> String {
    let noun = if n == N::from(1u8) { one } else { many };
    format!("{n} {noun}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const PLURALS: &[&str] = &[
        "seasons",
        "episodes",
        "items",
        "tracks",
        "titles",
        "results",
        "channels",
        "services",
        "programmes",
        "sources",
        "servers",
        "devices",
        "packages",
        "libraries",
        "transponders",
        "movies",
        "shows",
        "songs",
        "albums",
        "files",
        "photos",
        "seconds",
        "minutes",
        "hours",
        "days",
    ];

    fn bare_plural(line: &str) -> bool {
        line.split('{').skip(1).any(|part| {
            let Some((_, after)) = part.split_once('}') else {
                return false;
            };
            let after = after.trim_start_matches(['{', '}']);
            after
                .split(|c: char| !c.is_ascii_alphabetic())
                .filter(|w| !w.is_empty() && *w != "new")
                .take(1)
                .any(|w| after.starts_with(' ') && PLURALS.contains(&w))
        })
    }

    fn scan(dir: &Path, hits: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                scan(&path, hits);
            } else if path.extension().is_some_and(|e| e == "rs")
                && !path.ends_with("tv-core/src/count.rs")
            {
                let text = std::fs::read_to_string(&path).unwrap();
                for (i, line) in text.lines().enumerate() {
                    if bare_plural(line) {
                        hits.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                    }
                }
            }
        }
    }

    #[test]
    fn one_of_anything_is_singular() {
        assert_eq!(counted(1u32, "season"), "1 season");
        assert_eq!(counted(2u32, "season"), "2 seasons");
        assert_eq!(counted(0usize, "item"), "0 items");
        assert_eq!(counted_as(1usize, "library", "libraries"), "1 library");
        assert_eq!(counted_as(3usize, "library", "libraries"), "3 libraries");
    }

    #[test]
    fn no_count_is_formatted_beside_a_fixed_plural() {
        assert!(bare_plural(r#"format!("{c} seasons")"#));
        assert!(bare_plural(r#"format!("{} new services", n)"#));
        assert!(!bare_plural(r#"format!("{} of {}", a, b)"#));
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut hits = Vec::new();
        for krate in std::fs::read_dir(crates).unwrap() {
            let src = krate.unwrap().path().join("src");
            if src.is_dir() {
                scan(&src, &mut hits);
            }
        }
        assert!(hits.is_empty(), "use count::counted:\n{}", hits.join("\n"));
    }
}
