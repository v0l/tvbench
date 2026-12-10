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

pub fn resolve(
    env: &dyn Fn(&str) -> Option<String>,
    refuse_real: bool,
) -> Result<PathBuf, String> {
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

pub fn sandbox_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("tvbench-test-config-{}", std::process::id()));
        if let Err(e) = std::fs::create_dir_all(&dir) {
            panic!("cannot create the test config directory {}: {e}", dir.display());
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
        assert_eq!(resolve(&env, false).unwrap(), PathBuf::from("/tmp/x/tvbench"));
        let env = env_of(&[("HOME", "/tmp/h")]);
        assert_eq!(resolve(&env, false).unwrap(), PathBuf::from("/tmp/h/.config/tvbench"));
    }
}
