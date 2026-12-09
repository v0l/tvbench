use std::path::Path;

use tv_core::store;

pub fn is_command(args: &[String]) -> bool {
    matches!(args.first().map(String::as_str), Some("config") | Some("db"))
}

pub fn run(args: &[String], dir: &Path, stdin: &mut dyn FnMut() -> String) -> Result<String, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["config", "path"] => Ok(format!("{}\n", dir.display())),
        ["config", "export"] => store::export_toml(dir, false),
        ["config", "export", "--with-secrets"] => store::export_toml(dir, true),
        ["config", "import", file] => import(dir, file, stdin),
        ["config", "get", key] => get(dir, key),
        ["config", "set", key, value] => set(dir, key, value),
        ["config", "keys"] => Ok(tv_store::settings::names().join("\n") + "\n"),
        ["db", "check"] => check(dir),
        ["db", "clear-cache"] => {
            store::clear_cache(dir)?;
            Ok("library.db cleared, config.db untouched\n".into())
        }
        _ => Err(USAGE.to_string()),
    }
}

pub const USAGE: &str = "usage: tvbench config path | export [--with-secrets] | import FILE | get KEY | set KEY VALUE | keys\n       tvbench db check | clear-cache";

fn import(dir: &Path, file: &str, stdin: &mut dyn FnMut() -> String) -> Result<String, String> {
    let text = if file == "-" {
        stdin()
    } else {
        std::fs::read_to_string(file).map_err(|e| format!("Cannot read {file}: {e}"))?
    };
    let n = store::import_toml(dir, &text)?;
    Ok(format!("imported {n} providers\n"))
}

fn get(dir: &Path, key: &str) -> Result<String, String> {
    if let Some(reference) = key.strip_prefix("secret.") {
        return store::config_store(dir)?
            .secret(reference)
            .map(|s| format!("{s}\n"))
            .ok_or_else(|| format!("No secret named {reference}"));
    }
    Ok(format!("{}\n", store::config_store(dir)?.setting_value(key)?))
}

fn set(dir: &Path, key: &str, value: &str) -> Result<String, String> {
    let s = store::config_store(dir)?;
    if let Some(reference) = key.strip_prefix("secret.") {
        s.set_secret(reference, value)?;
        return Ok(format!("secret {reference} set\n"));
    }
    let json = if serde_json::from_str::<serde_json::Value>(value).is_ok() {
        value.to_string()
    } else {
        serde_json::to_string(value).map_err(|e| e.to_string())?
    };
    s.set_setting_raw(key, &json)?;
    Ok(format!("{key} = {json}\n"))
}

fn check(dir: &Path) -> Result<String, String> {
    let config = store::config_store(dir)?;
    let c = config.check()?;
    let library = store::library_store(dir)?;
    let mut out = format!(
        "config.db: integrity {}, schema {} of {}, {} bytes\n",
        c.integrity, c.schema, c.latest, c.bytes
    );
    out.push_str(&format!(
        "library.db: integrity {}, schema {} of {}, {} bytes\n",
        library.integrity()?,
        library.schema()?,
        library.latest(),
        library.bytes()
    ));
    for (table, n) in library.counts()? {
        out.push_str(&format!("  {table}: {n}\n"));
    }
    out.push_str(&format!(
        "providers {}, secrets {}, settings {}\n",
        config.providers()?.len(),
        config.secret_references()?.len(),
        config.stored_settings()?.len()
    ));
    if c.integrity != "ok" {
        return Err(out);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("tvb-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn go(args: &[&str], d: &Path) -> Result<String, String> {
        let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        run(&a, d, &mut || String::new())
    }

    #[test]
    fn get_and_set_round_trip_a_setting_and_refuse_unknown_keys() {
        let d = dir("kv");
        assert_eq!(go(&["config", "get", "key_hints"], &d).unwrap(), "true\n");
        go(&["config", "set", "key_hints", "false"], &d).unwrap();
        assert_eq!(go(&["config", "get", "key_hints"], &d).unwrap(), "false\n");
        assert!(go(&["config", "set", "nonsense", "1"], &d).is_err());
        assert!(go(&["config", "get", "nonsense"], &d).is_err());
        assert!(go(&["config", "frob"], &d).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn export_hides_secrets_and_the_secret_prefix_reaches_them() {
        let d = dir("secret");
        go(&["config", "set", "secret.jf", "u:tok"], &d).unwrap();
        assert!(!go(&["config", "export"], &d).unwrap().contains("u:tok"));
        assert!(go(&["config", "export", "--with-secrets"], &d).unwrap().contains("u:tok"));
        assert_eq!(go(&["config", "get", "secret.jf"], &d).unwrap(), "u:tok\n");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn import_then_export_gives_the_same_list_and_db_check_reports_ok() {
        let d = dir("rt");
        let f = d.with_extension("toml");
        std::fs::write(&f, "[[provider]]\nid = \"a\"\ntype = \"local_folder\"\npath = \"/m\"\n").unwrap();
        assert_eq!(go(&["config", "import", f.to_str().unwrap()], &d).unwrap(), "imported 1 providers\n");
        assert!(go(&["config", "export"], &d).unwrap().contains("id = \"a\""));
        let check = go(&["db", "check"], &d).unwrap();
        assert!(check.contains("config.db: integrity ok") && check.contains("library.db: integrity ok"), "{check}");
        assert!(go(&["config", "path"], &d).unwrap().contains("tvb-cli-rt"));
        let _ = std::fs::remove_dir_all(d);
        let _ = std::fs::remove_file(f);
    }
}
