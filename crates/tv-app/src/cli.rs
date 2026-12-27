use std::path::Path;

use tv_core::store;

pub fn is_command(args: &[String]) -> bool {
    matches!(
        args.first().map(String::as_str),
        Some("config") | Some("db") | Some("log")
    )
}

pub fn run(
    args: &[String],
    dir: &Path,
    stdin: &mut dyn FnMut() -> String,
) -> Result<String, String> {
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
        ["log", "path"] => Ok(format!("{}\n", crate::logging::log_path(dir).display())),
        ["log", "tail"] => Ok(log_tail(dir, 50)),
        ["log", "tail", "-n", n] => Ok(log_tail(dir, n.parse().map_err(|_| USAGE.to_string())?)),
        ["log", "export"] => Ok(crate::logging::export(dir)),
        ["log", "level"] => Ok(format!(
            "{}\n",
            store::config_store(dir)?.setting(&tv_store::settings::LOG_LEVEL)
        )),
        ["log", "level", filter] => log_level(dir, filter),
        _ => Err(USAGE.to_string()),
    }
}

pub const PLAY_USAGE: &str = "usage: tvbench play caps [--prefer PREFERENCE] [--json]\n       tvbench play tv [--json]\n       tvbench play display [--json]\n       tvbench play measure-audio [--seconds N] [--json]\n       tvbench play plan SOURCE [--quality ID] [--start N] [--prefer PREFERENCE] [--json]\n       tvbench play read SOURCE [--start N] [--seconds N] [--json]\n       tvbench play check SOURCE [--quality ID] [--start N] [--seconds N] [--null-audio] [--software|--hardware] [--mask-16bit] [--pause-for N] [--switch-audio next|TRACK [--switch-after N]] [--prefer PREFERENCE] [--then-prefer PREFERENCE] [--json]\n       SOURCE is a file, a URL or a provider:id item\n       on Android: adb shell content call --uri content://io.v0l.tvbench.play --method check --arg 'SOURCE --seconds 8' (or caps, plan)";

pub fn is_help(args: &[String]) -> bool {
    matches!(args, [a] if a == "--help" || a == "-h")
}

pub fn app_usage() -> String {
    #[cfg(feature = "os")]
    let ssh = format!(
        "\n       tvbench ssh [status [--json] | on | off]\n       {}",
        crate::wifi_cli::USAGE.replace("usage: ", "")
    );
    #[cfg(not(feature = "os"))]
    let ssh = "";
    let share = format!(
        "\n       {}",
        crate::share_cli::USAGE.replace("usage: ", "")
    );
    format!(
        "usage: tvbench [--version | --help]\n       tvbench --bench [--bench-headless] [--bench-item ITEM] [--bench-secs N] [--bench-scenario NAME] [--bench-out DIR]\n       {}\n       {}\n       {}\n       {}\n       {}{ssh}{share}\n       {}",
        USAGE.replace("usage: ", "").replace('\n', "\n       "),
        crate::source_cli::USAGE
            .replace("usage: ", "")
            .replace('\n', "\n       "),
        crate::remote_cli::USAGE.replace("usage: ", ""),
        crate::report_cli::USAGE
            .replace("usage: ", "")
            .replace('\n', "\n       "),
        PLAY_USAGE.replace("usage: ", "").replace('\n', "\n       "),
        "With no arguments tvbench starts the app."
    )
}

pub struct Launch {
    pub options: Option<crate::bench::options::Options>,
}

pub fn check_launch(
    args: &[String],
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Launch, String> {
    let options = crate::bench::options::parse_args(args, env)?;
    match unknown_arguments(args, options.is_some()) {
        Some(message) => Err(message),
        None => Ok(Launch { options }),
    }
}

pub fn unknown_arguments(args: &[String], bench_requested: bool) -> Option<String> {
    let unknown: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !is_launch_parameters(a))
        .collect();
    if unknown.is_empty() || bench_requested {
        return None;
    }
    Some(format!(
        "unknown arguments: {}\n{}",
        unknown.join(" "),
        app_usage()
    ))
}

fn is_launch_parameters(arg: &str) -> bool {
    arg.starts_with('{')
        && serde_json::from_str::<serde_json::Value>(arg).is_ok_and(|v| v.is_object())
}

pub const USAGE: &str = "usage: tvbench config path | export [--with-secrets] | import FILE | get KEY | set KEY VALUE | keys\n       tvbench db check | clear-cache\n       tvbench log path | tail [-n N] | export | level [info|debug|trace|FILTER]";

fn log_tail(dir: &Path, n: usize) -> String {
    tv_core::redact::redact(&crate::logging::tail(&crate::logging::read_all(dir), n))
}

fn log_level(dir: &Path, filter: &str) -> Result<String, String> {
    let filter = filter.trim();
    if filter.is_empty() || filter.contains(char::is_whitespace) {
        return Err(USAGE.to_string());
    }
    store::config_store(dir)?.set_setting(&tv_store::settings::LOG_LEVEL, &filter.to_string())?;
    Ok(format!(
        "log level {filter} saved, the app uses {} from its next start\n",
        crate::logging::saved_spec(filter)
    ))
}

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
    Ok(format!(
        "{}\n",
        store::config_store(dir)?.setting_value(key)?
    ))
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

    #[test]
    fn unknown_arguments_print_usage_instead_of_starting_the_app() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(unknown_arguments(&[], false).is_none());
        assert!(unknown_arguments(&a(&["--bench"]), true).is_none());
        assert!(
            unknown_arguments(
                &a(&[r#"{"@system_native_app":true,"nid":"io.v0l.tvbench"}"#]),
                false
            )
            .is_none()
        );
        assert!(unknown_arguments(&a(&["{not json"]), false).is_some());
        for bad in [&["--wat"][..], &["play"], &["nonsense", "x"], &["-x"]] {
            let message = unknown_arguments(&a(bad), false).unwrap();
            assert!(message.contains("usage: tvbench"), "{message}");
            assert!(message.contains("play check"));
        }
        assert!(is_help(&a(&["--help"])) && is_help(&a(&["-h"])));
        assert!(check_launch(&a(&["--bench-scale", "9"]), &|_| None).is_err());
        assert!(check_launch(&a(&["--bench-scale"]), &|_| None).is_err());
        assert!(!is_help(&a(&["--help", "x"])));
    }

    const LAUNCH_SHAPES: &[(&str, &[&str])] = &[
        ("desktop binary", &[]),
        ("pi systemd unit through cage", &[]),
        ("sway kiosk exec", &[]),
        ("direct boot (tvbench-start)", &[]),
        ("ios app", &[]),
        (
            "webos sam",
            &[r#"{"@system_native_app":true,"nid":"io.v0l.tvbench"}"#],
        ),
        (
            "webos sam with launch params",
            &[r#"{"@system_native_app":true,"nid":"io.v0l.tvbench","params":{"a":1}}"#],
        ),
        (
            "bench",
            &["--bench", "--bench-headless", "--bench-secs", "5"],
        ),
        (
            "bench with item",
            &["--bench", "--bench-item", "x", "--bench-scale", "0.5"],
        ),
    ];

    #[test]
    fn no_launch_shape_is_refused() {
        for (shape, args) in LAUNCH_SHAPES {
            let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            if let Err(e) = check_launch(&args, &|_| None) {
                panic!("{shape} would exit before the app starts: {e}");
            }
        }
    }

    #[test]
    fn cli_and_play_shapes_never_reach_the_launch_check() {
        for args in [
            &["config", "path"][..],
            &["db", "check"],
            &["log", "tail"],
            &["--version"],
            &["--help"],
        ] {
            let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            assert!(is_command(&args) || is_help(&args) || args == ["--version"]);
        }
    }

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
        assert!(
            go(&["config", "export", "--with-secrets"], &d)
                .unwrap()
                .contains("u:tok")
        );
        assert_eq!(go(&["config", "get", "secret.jf"], &d).unwrap(), "u:tok\n");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn import_then_export_gives_the_same_list_and_db_check_reports_ok() {
        let d = dir("rt");
        let f = d.with_extension("toml");
        std::fs::write(
            &f,
            "[[provider]]\nid = \"a\"\ntype = \"local_folder\"\npath = \"/m\"\n",
        )
        .unwrap();
        assert_eq!(
            go(&["config", "import", f.to_str().unwrap()], &d).unwrap(),
            "imported 1 providers\n"
        );
        assert!(
            go(&["config", "export"], &d)
                .unwrap()
                .contains("id = \"a\"")
        );
        let check = go(&["db", "check"], &d).unwrap();
        assert!(
            check.contains("config.db: integrity ok") && check.contains("library.db: integrity ok"),
            "{check}"
        );
        assert!(go(&["config", "path"], &d).unwrap().contains("tvb-cli-rt"));
        let _ = std::fs::remove_dir_all(d);
        let _ = std::fs::remove_file(f);
    }

    fn log_fixture(d: &Path) {
        let logs = crate::logging::log_dir(d);
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            logs.join("tvbench_r2026-12-12_10-00-00.log"),
            "2026-12-12T10:00:00.000Z INFO tv_app [main] oldest\n",
        )
        .unwrap();
        std::fs::write(
            logs.join("tvbench_r2026-12-12_11-00-00.log"),
            "2026-12-12T11:00:00.000Z INFO tv_app [main] middle\n2026-12-12T11:00:01.000Z WARN tv_providers::iptv [w] GET http://h/get.php?username=bob&password=CANARY9 refused\n",
        )
        .unwrap();
        let current: String = (0..30)
            .map(|i| format!("2026-12-12T12:00:{i:02}.000Z INFO tv_app [main] now {i}\n"))
            .collect();
        std::fs::write(logs.join("tvbench.log"), current).unwrap();
    }

    #[test]
    fn log_tail_gives_the_last_lines_across_rotated_files() {
        let d = dir("logtail");
        log_fixture(&d);
        let out = go(&["log", "tail", "-n", "3"], &d).unwrap();
        assert_eq!(out.lines().collect::<Vec<_>>().len(), 3);
        assert!(out.ends_with("now 29\n"), "{out}");
        let all = go(&["log", "tail", "-n", "100"], &d).unwrap();
        assert!(all.starts_with("2026-12-12T10:00:00.000Z INFO tv_app [main] oldest"));
        assert!(!all.contains("CANARY9"));
        assert!(go(&["log", "tail", "-n", "x"], &d).is_err());
        assert!(
            go(&["log", "path"], &d)
                .unwrap()
                .trim_end()
                .replace('\\', "/")
                .ends_with("logs/tvbench.log")
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn log_export_lists_files_oldest_first_with_secrets_hidden() {
        let d = dir("logexport");
        log_fixture(&d);
        let out = go(&["log", "export"], &d).unwrap();
        let heads: Vec<&str> = out.lines().filter(|l| l.starts_with("==> ")).collect();
        assert_eq!(
            heads,
            [
                "==> tvbench_r2026-12-12_10-00-00.log <==",
                "==> tvbench_r2026-12-12_11-00-00.log <==",
                "==> tvbench.log <=="
            ]
        );
        assert!(!out.contains("CANARY9"), "{out}");
        assert!(out.contains("password=*"));
        assert!(out.trim_end().ends_with("now 29"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn log_level_is_saved_in_config_db() {
        let d = dir("loglevel");
        assert_eq!(go(&["log", "level"], &d).unwrap(), "info\n");
        let said = go(&["log", "level", "debug"], &d).unwrap();
        assert!(said.contains("tv_app=debug"), "{said}");
        assert_eq!(go(&["log", "level"], &d).unwrap(), "debug\n");
        assert_eq!(crate::logging::saved_level(&d).as_deref(), Some("debug"));
        let _ = std::fs::remove_dir_all(d);
    }
}
