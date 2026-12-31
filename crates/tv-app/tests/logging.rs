use std::path::{Path, PathBuf};

use tv_app::logging;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-logging-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn rust_log_wins_then_tvbench_trace_then_the_setting() {
    let f = logging::filter_spec;
    assert_eq!(
        f(&[Some("tv_app=debug"), Some("trace")], Some("info")),
        "tv_app=debug"
    );
    assert_eq!(f(&[None, Some("trace")], Some("info")), "trace");
    assert_eq!(
        f(&[Some(" "), None], Some("debug")),
        logging::ours_at("debug")
    );
    assert_eq!(f(&[None, None], None), logging::ours_at("info"));
    assert!(logging::ours_at("info").starts_with("warn,"));
    assert!(logging::ours_at("info").contains("tv_providers=info"));
    assert!(
        logging::ours_at("info").contains("lumina_video_core=info"),
        "the player lives in lumina: its open, route and audio lines must reach the log"
    );
    assert!(
        logging::ours_at("info").contains("sharebench=info"),
        "share discovery lines (advertising, browsing) must reach the log"
    );
}

#[test]
fn the_log_budget_follows_the_free_space_the_share_and_the_covered_minutes() {
    let m = logging::MEASURED.bytes_per_minute;
    let gib = 1024 * 1024 * 1024;
    let roomy = logging::budget(Some(100 * gib), 150, 2);
    assert_eq!(roomy.rotate_bytes, m * 150);
    assert_eq!(roomy.keep_files as u64, 2 * gib / roomy.rotate_bytes);
    let tight = logging::budget(Some(966 * 1024 * 1024), 150, 2);
    assert!(tight.rotate_bytes * tight.keep_files as u64 <= 966 * 1024 * 1024 / 100 * 2);
    let tiny = logging::budget(Some(1024 * 1024), 150, 2);
    assert!(
        tiny.rotate_bytes * tiny.keep_files as u64 <= 1024 * 1024 / 100 * 2 + tiny.rotate_bytes
    );
    assert!(tiny.keep_files as u64 >= logging::MIN_KEEP_FILES);
    let more = logging::budget(Some(100 * gib), 300, 2);
    assert_eq!(more.rotate_bytes, 2 * roomy.rotate_bytes);
    let unknown = logging::budget(None, 150, 2);
    assert_eq!(unknown.rotate_bytes, m * 150);
}

#[cfg(target_os = "linux")]
#[test]
fn the_free_space_comes_from_the_volume_the_log_is_written_to() {
    let dir = scratch("free");
    let free = logging::free_bytes(&logging::log_dir(&dir)).expect("statvfs");
    assert!(free > 0);
    let from_df = std::process::Command::new("df")
        .args(["--output=avail", "-B1"])
        .arg(&dir)
        .output()
        .unwrap();
    let df: u64 = String::from_utf8_lossy(&from_df.stdout)
        .lines()
        .nth(1)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        free.abs_diff(df) < free / 10 + 64 * 1024 * 1024,
        "{free} vs {df}"
    );
}

#[cfg(target_os = "linux")]
const OBSERVED_BYTES_PER_MINUTE: std::ops::RangeInclusive<u64> = 4056..=4506;
#[cfg(target_os = "linux")]
const DEVICE_DIR: &str = "/var/lib/tvbench";

#[cfg(target_os = "linux")]
fn measure_menus_bytes_per_minute() -> u64 {
    let dir =
        scratch(&format!("measure-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_tvbench"))
        .args([
            "--bench",
            "--bench-headless",
            "--bench-scenario",
            "menus",
            "--bench-out",
        ])
        .arg(dir.join("out"))
        .env("TVBENCH_CONFIG_DIR", dir.join("cfg"))
        .env("TVBENCH_CACHE", dir.join("cache"))
        .env("VK_ICD_FILENAMES", "/usr/share/vulkan/icd.d/lvp_icd.json")
        .env("__EGL_VENDOR_LIBRARY_FILENAMES", "/nonexistent")
        .env_remove("RUST_LOG")
        .env_remove("TVBENCH_LOG")
        .env_remove("TVBENCH_TRACE")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.code().is_some(), "{status:?}");
    let run_dir = dir.to_string_lossy().into_owned();
    let bytes: usize = logging::files_oldest_first(&dir.join("cfg"))
        .iter()
        .map(|p| {
            std::fs::read_to_string(p)
                .unwrap()
                .replace(&run_dir, DEVICE_DIR)
                .len()
        })
        .sum();
    assert!(bytes > 0, "the run wrote no log");
    let scripted = tv_app::bench::scenario::load("menus", None)
        .unwrap()
        .scripted_secs();
    (bytes as f64 * 60.0 / scripted) as u64
}

#[cfg(target_os = "linux")]
#[test]
fn the_measured_volume_is_the_menus_run_re_measured_within_its_observed_spread() {
    assert_eq!(
        *OBSERVED_BYTES_PER_MINUTE.end(),
        logging::MEASURED.bytes_per_minute
    );
    let r = measure_menus_bytes_per_minute();
    println!("re-measured bytes per minute {r}, observed spread {OBSERVED_BYTES_PER_MINUTE:?}");
    assert!(
        r <= logging::MEASURED.bytes_per_minute,
        "{r} is above the measured ceiling"
    );
}

const CHILD: &str = "TVB_LOGGING_CHILD";

#[test]
fn logging_child() {
    let Ok(dir) = std::env::var(CHILD) else {
        return;
    };
    let dir = Path::new(&dir);
    assert!(logging::init_with_spec(dir, &logging::saved_spec("info")));
    tv_app::diag::install_panic_hook(None);
    log::info!(target: "tv_app::child", "child up GET https://h/x?api_key=CANARY42");
    log::debug!(target: "tv_app::child", "hidden at info");
    let v: Option<u8> = std::env::var("TVB_LOGGING_NEVER_SET").ok().map(|_| 1);
    v.expect("tuner lock lost in child");
}

#[test]
fn a_panic_reaches_the_log_with_place_and_backtrace_and_secrets_stay_out() {
    let dir = scratch("panic");
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "logging_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, &dir)
        .env("TVBENCH_CONFIG_DIR", &dir)
        .env_remove("RUST_LOG")
        .env_remove("TVBENCH_LOG")
        .env_remove("TVBENCH_TRACE")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let text = logging::read_all(&dir);
    assert!(
        text.contains("child up GET https://h/x?api_key=*"),
        "{text}"
    );
    assert!(!text.contains("CANARY42"));
    assert!(!text.contains("hidden at info"));
    assert!(text.contains(" ERROR "), "{text}");
    assert!(text.contains("tuner lock lost in child"), "{text}");
    assert!(text.contains("logging.rs"), "place missing: {text}");
    assert!(text.contains("logging_child"), "backtrace missing: {text}");
    assert!(logging::log_path(&dir).exists(), "tvbench.log path is kept");
    println!("{}", text.lines().take(3).collect::<Vec<_>>().join("\n"));
}

#[test]
fn the_panic_line_is_never_lost_in_fifty_crashes_under_cpu_load() {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let burners: Vec<_> = (0..std::thread::available_parallelism().map_or(2, |n| n.get() / 4))
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            })
        })
        .collect();
    let started = std::time::Instant::now();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let running = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let most = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let next = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let runs: Vec<_> = (0..cores)
        .map(|_| {
            let (next, running, most) = (next.clone(), running.clone(), most.clone());
            std::thread::spawn(move || {
                std::iter::from_fn(|| {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    (i < 50).then_some(i)
                })
                .map(|i| {
                    let now = running.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    most.fetch_max(now, std::sync::atomic::Ordering::SeqCst);
                    let dir = scratch(&format!("panic-loop-{i}"));
                    std::process::Command::new(std::env::current_exe().unwrap())
                        .args([
                            "--exact",
                            "logging_child",
                            "--nocapture",
                            "--test-threads=1",
                        ])
                        .env(CHILD, &dir)
                        .env("TVBENCH_CONFIG_DIR", &dir)
                        .env_remove("RUST_LOG")
                        .env_remove("TVBENCH_LOG")
                        .env_remove("TVBENCH_TRACE")
                        .output()
                        .unwrap();
                    running.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    logging::read_all(&dir)
                })
                .collect::<Vec<String>>()
            })
        })
        .collect();
    let logs: Vec<String> = runs.into_iter().flat_map(|h| h.join().unwrap()).collect();
    assert_eq!(logs.len(), 50);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for b in burners {
        b.join().unwrap();
    }
    println!("50 crashes in {:?}", started.elapsed());
    let missed = logs
        .iter()
        .filter(|t| !t.contains("tuner lock lost in child"))
        .count();
    assert_eq!(missed, 0, "{missed} of 50 crashes lost the panic line");
    let most = most.load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        most <= cores,
        "{most} crashes at once on {cores} cores: each loads the debug info for its backtrace"
    );
}

#[test]
fn an_old_rolling_log_is_adopted_and_the_saved_level_still_applies() {
    let dir = scratch("migrate");
    let logs = logging::log_dir(&dir);
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(
        logs.join("tvbench.log"),
        "2026-12-12T10:00:00.000Z INFO tv_app [main] before the switch\n",
    )
    .unwrap();
    std::fs::write(
        logs.join("tvbench.log.1"),
        "2026-12-12T09:00:00.000Z INFO tv_app [main] older\n",
    )
    .unwrap();
    tv_core::store::config_store(&dir)
        .unwrap()
        .set_setting(&tv_store::settings::LOG_LEVEL, &"debug".to_string())
        .unwrap();
    assert_eq!(logging::saved_level(&dir).as_deref(), Some("debug"));
    assert!(logging::init_with_spec(
        &dir,
        &logging::from_env_and(logging::saved_level(&dir).as_deref())
    ));
    log::debug!(target: "tv_app::nav", "shown at debug");
    log::trace!(target: "tv_app::nav", "hidden at debug");
    logging::set_saved_level("info");
    log::debug!(target: "tv_app::nav", "hidden after the switch to info");
    log::info!(target: "tv_app::nav", "shown after the switch");
    logging::shutdown();
    let text = logging::read_all(&dir);
    assert!(
        text.contains("before the switch") && text.contains("older"),
        "{text}"
    );
    assert!(
        text.contains("shown at debug") && text.contains("shown after the switch"),
        "{text}"
    );
    assert!(
        !text.contains("hidden at debug") && !text.contains("hidden after"),
        "{text}"
    );
    assert!(text.find("older").unwrap() < text.find("before the switch").unwrap());
    assert!(logging::log_path(&dir).exists());
}
