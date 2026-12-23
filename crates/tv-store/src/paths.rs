use std::path::{Path, PathBuf};

pub const CONFIG_DIR_VAR: &str = "TVBENCH_CONFIG_DIR";
pub const REFUSE_VAR: &str = "TVBENCH_REFUSE_REAL_CONFIG";
pub const ALLOW_VAR: &str = "TVBENCH_ALLOW_REAL_CONFIG";

pub fn refusing_real_config() -> bool {
    cfg!(test)
        || std::env::var(REFUSE_VAR).is_ok_and(|v| !v.is_empty() && v != "0")
        || (std::env::var_os("CARGO_MANIFEST_DIR").is_some()
            && std::env::var_os(ALLOW_VAR).is_none())
}

pub fn resolve(env: &dyn Fn(&str) -> Option<String>, refuse_real: bool) -> Result<PathBuf, String> {
    if let Some(d) = env(CONFIG_DIR_VAR) {
        return Ok(PathBuf::from(d));
    }
    if refuse_real {
        return Err(format!(
            "refusing to open the real tvbench config directory under test: set {CONFIG_DIR_VAR} to a temporary directory (or {ALLOW_VAR}=1 for a deliberate cargo run on your own config)"
        ));
    }
    let base = env("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env("HOME").map(|h| Path::new(&h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/etc"));
    Ok(base.join("tvbench"))
}

pub fn config_dir() -> PathBuf {
    if let Ok(dir) = resolve(&|k| std::env::var(k).ok(), refusing_real_config()) {
        return dir;
    }
    sandbox_dir()
}

const SANDBOX_PREFIX: &str = "tvbench-test-config-";

fn target_dir_of(exe: &Path) -> Option<(&Path, &'static str)> {
    let named = |dir: &Path, name: &str| dir.file_name() == Some(name.as_ref());
    let dir = exe.parent()?;
    let profile = if named(dir, "deps") {
        dir.parent()
    } else if named(dir, "out") {
        dir.ancestors()
            .nth(3)
            .filter(|d| named(d, "build"))
            .and_then(Path::parent)
    } else {
        Some(dir).filter(|d| named(d, "debug") || named(d, "release"))
    };
    if let Some(target) = profile.and_then(Path::parent) {
        return Some((target, "cargo layout"));
    }
    exe.ancestors()
        .find(|a| a.join("CACHEDIR.TAG").is_file())
        .map(|target| (target, "CACHEDIR.TAG"))
}

fn sandbox_root() -> PathBuf {
    let exe = std::env::current_exe().ok();
    let (root, source) = match exe.as_deref().and_then(target_dir_of) {
        Some((target, source)) => (target.join("tmp"), source),
        None => (std::env::temp_dir(), "system temp dir"),
    };
    log::info!("test config sandbox root {} from {source}", root.display());
    root
}

fn remove_dead_sandboxes(root: &Path) {
    let processes = Path::new("/proc");
    if !processes.join("self").exists() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let dead = entry
            .file_name()
            .to_str()
            .and_then(|n| n.strip_prefix(SANDBOX_PREFIX))
            .and_then(|pid| pid.parse::<u32>().ok())
            .is_some_and(|pid| !processes.join(pid.to_string()).exists());
        if dead {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub fn sandbox_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let root = sandbox_root();
        remove_dead_sandboxes(&root);
        let dir = root.join(format!("{SANDBOX_PREFIX}{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            panic!(
                "cannot create the test config directory {}: {e}",
                dir.display()
            );
        }
        dir
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn a_cargo_built_binary_names_its_target_dir_with_no_marker() {
        for (exe, target) in [
            ("/nowhere/target/debug/deps/t-1", "/nowhere/target"),
            (
                "/nowhere/t/aarch64-linux/release/deps/t-1",
                "/nowhere/t/aarch64-linux",
            ),
            (
                "/nowhere/target/debug/build/p/0a/out/t-1",
                "/nowhere/target",
            ),
            ("/nowhere/target/release/tvbench", "/nowhere/target"),
        ] {
            let got = target_dir_of(Path::new(exe)).map(|(t, _)| t);
            assert_eq!(got, Some(Path::new(target)), "{exe}");
        }
        assert_eq!(target_dir_of(Path::new("/nowhere/bin/tvbench")), None);
    }

    #[test]
    fn the_home_directory_is_refused_when_guarded() {
        let env = env_of(&[("HOME", "/tmp/h"), ("XDG_CONFIG_HOME", "/tmp/x")]);
        let err = resolve(&env, true).unwrap_err();
        assert!(err.contains("refusing"), "{err}");
    }

    #[test]
    fn an_explicit_directory_wins_when_guarded() {
        let env = env_of(&[("TVBENCH_CONFIG_DIR", "/tmp/c"), ("HOME", "/tmp/h")]);
        assert_eq!(resolve(&env, true).unwrap(), PathBuf::from("/tmp/c"));
    }

    #[test]
    fn unguarded_falls_back_to_xdg_then_home() {
        let env = env_of(&[("HOME", "/tmp/h"), ("XDG_CONFIG_HOME", "/tmp/x")]);
        assert_eq!(
            resolve(&env, false).unwrap(),
            PathBuf::from("/tmp/x/tvbench")
        );
        let env = env_of(&[("HOME", "/tmp/h")]);
        assert_eq!(
            resolve(&env, false).unwrap(),
            PathBuf::from("/tmp/h/.config/tvbench")
        );
    }
}
