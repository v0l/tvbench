use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use flexi_logger::{
    Cleanup, Criterion, DeferredNow, Duplicate, FileSpec, Logger, LoggerHandle, Naming, Record,
    WriteMode,
};

pub const FILE_NAME: &str = "tvbench.log";
pub const OUR_CRATES: [&str; 6] = [
    "tvbench",
    "tv_app",
    "tv_core",
    "tv_providers",
    "tv_store",
    "tv_update",
];
pub const LEVELS: [&str; 3] = ["info", "debug", "trace"];
pub const ENV_SPECS: [&str; 3] = ["TVBENCH_LOG", "RUST_LOG", "TVBENCH_TRACE"];

pub const MEASURED_INFO_BYTES_PER_MINUTE: u64 = 22_700;
pub const MEASURED_INFO_LINES_PER_MINUTE: u64 = 204;
pub const MEASURED_BUSIEST_LINES_PER_MINUTE: u64 = 245;
pub const FILE_COVERS_MINUTES: u64 = 150;
pub const ROTATE_BYTES: u64 = MEASURED_INFO_BYTES_PER_MINUTE * FILE_COVERS_MINUTES;
pub const SMALLEST_FREE_BYTES: u64 = 966 * 1024 * 1024;
pub const LOG_SHARE_OF_FREE: u64 = 50;
pub const KEEP_FILES: usize = (SMALLEST_FREE_BYTES / LOG_SHARE_OF_FREE / ROTATE_BYTES) as usize;
pub const LINE_BYTES: usize =
    (MEASURED_INFO_BYTES_PER_MINUTE / MEASURED_INFO_LINES_PER_MINUTE) as usize;
pub const POOL_LINES: usize = (MEASURED_BUSIEST_LINES_PER_MINUTE / 60 + 1) as usize;
pub const FLUSH_EVERY: Duration = flexi_logger::DEFAULT_FLUSH_INTERVAL;

const ROTATED_INFIX: &str = "r%Y-%m-%d_%H-%M-%S";
const ROTATED_PREFIX: &str = "tvbench_r";

static HANDLE: OnceLock<LoggerHandle> = OnceLock::new();

pub fn log_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("logs")
}

pub fn log_path(config_dir: &Path) -> PathBuf {
    log_dir(config_dir).join(FILE_NAME)
}

fn line_format(w: &mut dyn Write, now: &mut DeferredNow, record: &Record) -> std::io::Result<()> {
    let thread = std::thread::current();
    let thread = thread
        .name()
        .map_or_else(|| format!("{:?}", thread.id()), str::to_string);
    write!(
        w,
        "{}Z {} {} [{thread}] {}",
        now.format("%Y-%m-%dT%H:%M:%S%.3f"),
        record.level(),
        record.target(),
        tv_core::redact::redact(&record.args().to_string())
    )
}

fn start(spec: &str, file_dir: Option<&Path>) -> Option<&'static LoggerHandle> {
    let mut logger = Logger::try_with_str(spec)
        .ok()?
        .use_utc()
        .format(line_format);
    logger = match file_dir {
        Some(dir) => logger
            .log_to_file(
                FileSpec::default()
                    .directory(dir)
                    .basename("tvbench")
                    .suppress_timestamp(),
            )
            .rotate(
                Criterion::Size(ROTATE_BYTES),
                Naming::TimestampsCustomFormat {
                    current_infix: Some(""),
                    format: ROTATED_INFIX,
                },
                Cleanup::KeepLogFiles(KEEP_FILES),
            )
            .append()
            .write_mode(WriteMode::AsyncWith {
                pool_capa: POOL_LINES,
                message_capa: LINE_BYTES,
                flush_interval: FLUSH_EVERY,
            })
            .duplicate_to_stderr(Duplicate::All),
        None => logger.log_to_stderr(),
    };
    let handle = logger.start().ok()?;
    HANDLE.set(handle).ok()?;
    HANDLE.get()
}

pub fn init_logging(config_dir: &Path) -> bool {
    init_with_spec(
        config_dir,
        &from_env_and(saved_level(config_dir).as_deref()),
    )
}

pub fn init_with_spec(config_dir: &Path, spec: &str) -> bool {
    adopt_legacy_files(&log_dir(config_dir));
    start(spec, Some(&log_dir(config_dir))).is_some()
}

pub fn init_console() -> bool {
    let spec = if env_overrides() {
        from_env_and(None)
    } else {
        "warn".to_string()
    };
    start(&spec, None).is_some()
}

fn adopt_legacy_files(dir: &Path) {
    let legacy = (0..=KEEP_FILES).rev().map(|n| match n {
        0 => dir.join(FILE_NAME),
        n => dir.join(format!("{FILE_NAME}.{n}")),
    });
    for path in legacy {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let at: chrono::DateTime<chrono::Utc> = meta.modified().map(Into::into).unwrap_or_default();
        let stamp = at.format(ROTATED_INFIX);
        let target = (0..)
            .map(|n| dir.join(format!("tvbench_{stamp}.restart-{n:04}.log")))
            .find(|t| !t.exists());
        if let Some(target) = target {
            let _ = std::fs::rename(&path, target);
        }
    }
}

pub fn ours_at(level: &str) -> String {
    let mut spec = String::from("warn");
    for c in OUR_CRATES {
        spec.push_str(&format!(",{c}={level}"));
    }
    spec
}

pub fn saved_spec(saved: &str) -> String {
    let s = saved.trim();
    if s.is_empty() {
        ours_at("info")
    } else if LEVELS.contains(&s) || s == "warn" || s == "error" {
        ours_at(s)
    } else {
        s.to_string()
    }
}

pub fn filter_spec(given: &[Option<&str>], saved: Option<&str>) -> String {
    let given = given
        .iter()
        .flatten()
        .map(|s| s.trim())
        .find(|s| !s.is_empty() && flexi_logger::LogSpecification::parse(s).is_ok());
    match given {
        Some(s) => s.to_string(),
        None => saved_spec(saved.unwrap_or("info")),
    }
}

fn env_values() -> Vec<Option<String>> {
    ENV_SPECS.iter().map(|k| std::env::var(k).ok()).collect()
}

pub fn from_env_and(saved: Option<&str>) -> String {
    let values = env_values();
    let given: Vec<Option<&str>> = values.iter().map(Option::as_deref).collect();
    filter_spec(&given, saved)
}

pub fn env_overrides() -> bool {
    env_values().iter().flatten().any(|v| !v.trim().is_empty())
}

pub fn saved_level(config_dir: &Path) -> Option<String> {
    if !config_dir.join("config.db").exists() {
        return None;
    }
    let store = tv_core::store::config_store(config_dir).ok()?;
    Some(store.setting(&tv_store::settings::LOG_LEVEL))
}

pub fn set_saved_level(level: &str) {
    if env_overrides() {
        return;
    }
    if let Some(h) = HANDLE.get()
        && h.parse_new_spec(&saved_spec(level)).is_ok()
    {
        log::info!("log filter now {}", saved_spec(level));
    }
}

pub fn current_spec() -> String {
    HANDLE
        .get()
        .and_then(|h| h.current_log_spec().ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "none".into())
}

pub fn is_installed() -> bool {
    HANDLE.get().is_some()
}

pub fn flush() {
    if let Some(h) = HANDLE.get() {
        h.flush();
    }
}

pub fn flush_for_panic() {
    let on_main = std::thread::current().name() == Some("main");
    if on_main {
        shutdown();
    } else {
        flush();
    }
}

pub fn shutdown() {
    if let Some(h) = HANDLE.get() {
        h.shutdown();
    }
}

pub fn git_sha() -> &'static str {
    option_env!("TVBENCH_GIT_SHA").unwrap_or("unknown")
}

pub fn os_release() -> String {
    let pretty = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .map(|v| v.trim_matches('"').to_string())
        });
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|k| k.trim().to_string());
    match (pretty, kernel) {
        (Some(p), Some(k)) => format!("{p}, kernel {k}"),
        (Some(p), None) => p,
        (None, Some(k)) => format!("kernel {k}"),
        (None, None) => "unknown".into(),
    }
}

pub fn startup_lines(config_dir: &Path, data_dir: &Path) -> Vec<String> {
    vec![
        format!("{} starting", crate::about::banner()),
        format!(
            "platform {} {}, {}, {} cpus",
            std::env::consts::OS,
            std::env::consts::ARCH,
            os_release(),
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        ),
        format!("config dir {}", config_dir.display()),
        format!("data dir {}", data_dir.display()),
        format!("log filter {}", current_spec()),
    ]
}

pub fn log_startup(config_dir: &Path, data_dir: &Path) {
    for line in startup_lines(config_dir, data_dir) {
        log::info!("{line}");
    }
}

pub fn files_oldest_first(config_dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(log_dir(config_dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "log")
                && p.file_stem()
                    .is_some_and(|n| n.to_string_lossy().starts_with(ROTATED_PREFIX))
        })
        .collect();
    files.sort();
    files.extend(Some(log_path(config_dir)).filter(|p| p.exists()));
    files
}

pub fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = lines[lines.len().saturating_sub(n)..].join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

pub fn read_all(config_dir: &Path) -> String {
    files_oldest_first(config_dir)
        .iter()
        .filter_map(|p| std::fs::read(p).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect()
}

pub fn export(config_dir: &Path) -> String {
    let mut out = String::new();
    for p in files_oldest_first(config_dir) {
        if let Ok(bytes) = std::fs::read(&p) {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            out.push_str(&format!("==> {name} <==\n"));
            for line in String::from_utf8_lossy(&bytes).lines() {
                out.push_str(&tv_core::redact::redact(line));
                out.push('\n');
            }
        }
    }
    out
}

pub fn last_lines(config_dir: &Path, n: usize) -> Vec<String> {
    tail(&read_all(config_dir), n)
        .lines()
        .map(tv_core::redact::redact)
        .collect()
}

pub fn total_bytes(config_dir: &Path) -> u64 {
    files_oldest_first(config_dir)
        .iter()
        .filter_map(|p| p.metadata().ok())
        .map(|m| m.len())
        .sum()
}
