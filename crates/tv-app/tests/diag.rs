use std::path::Path;
use std::sync::Mutex;

use tv_app::diag::{SystemInfo, install_panic_hook};

static SERIAL: Mutex<()> = Mutex::new(());

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvbench-diag-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_pinned_uptime_overrides_the_real_one_for_stills() {
    use std::time::Duration;
    assert_eq!(
        tv_app::diag::pinned_uptime(Some("1800")),
        Some(Duration::from_secs(1800))
    );
    assert_eq!(tv_app::diag::pinned_uptime(Some("soon")), None);
    assert_eq!(tv_app::diag::pinned_uptime(None), None);
    let info = SystemInfo {
        uptime_secs: Some(1800),
        ..SystemInfo::default()
    };
    assert_eq!(info.uptime_label(), "30 min 0 s");
}

#[test]
fn panic_hook_writes_message_place_and_backtrace() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = scratch("panic");
    install_panic_hook(Some(dir.clone()));
    let result = std::thread::Builder::new()
        .name("scan".into())
        .spawn(|| {
            let v: Option<u8> = std::env::var("TVBENCH_DIAG_TEST_NEVER_SET").ok().map(|_| 1);
            v.expect("scan result missing")
        })
        .unwrap()
        .join();
    let _ = std::panic::take_hook();
    assert!(result.is_err());
    let text = std::fs::read_to_string(dir.join("panic.txt")).unwrap();
    assert!(text.starts_with("panic in thread scan at "), "{text}");
    assert!(text.contains("scan result missing"));
    assert!(text.contains("diag.rs"));
    assert!(text.contains("uptime="));
}

#[test]
fn the_system_row_says_how_often_the_box_restarted() {
    let dir = scratch("restarts");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let line = |boot: u32, ago: u64| format!("boot={boot} time={}\n", now - ago);
    let hint = |text: String| {
        std::fs::write(dir.join("boots.txt"), text).unwrap();
        SystemInfo::read(Some(&dir), Some(100), &dir.join("hwmon")).hint()
    };
    let steady = line(1, 9000) + &line(2, 7200) + &line(3, 600) + &line(4, 100);
    assert!(hint(steady).ends_with("restarted 2 times in the last hour"));
    assert!(hint(line(1, 100)).ends_with("restarted 0 times in the last hour"));
    let old_jump = line(2, 8000) + &line(3, 9000) + &line(4, 100);
    assert!(hint(old_jump).ends_with("restarted 1 time in the last hour"));
    let backwards = line(2, 50) + &line(3, 100);
    assert!(hint(backwards).ends_with("restart time unknown, the clock changed"));
    assert!(hint(line(2, 90_000)).ends_with("restart time unknown, the clock changed"));
}

#[test]
fn system_info_reads_boot_state_restarts_and_undervoltage() {
    let dir = scratch("info");
    std::fs::write(
        dir.join("state.env"),
        "boot_count=7\nprevious=unclean\nundervoltage_events=2\n",
    )
    .unwrap();
    std::fs::write(dir.join("launcher-stops-total"), "5\n9\n").unwrap();
    let hw = dir.join("hwmon/hwmon3");
    std::fs::create_dir_all(&hw).unwrap();
    std::fs::write(hw.join("name"), "rpi_volt\n").unwrap();
    std::fs::write(hw.join("in0_lcrit_alarm"), "1\n").unwrap();
    let info = SystemInfo::read(Some(&dir), Some(125), &dir.join("hwmon"));
    assert_eq!(info.boot_count, Some(7));
    assert_eq!(info.launcher_restarts, 2);
    assert_eq!(info.uptime_label(), "2 min 5 s");
    assert_eq!(
        info.previous_label(),
        "unclean, power was cut or the box reset"
    );
    assert_eq!(info.undervoltage_label(), "undervoltage now");
    assert_eq!(
        info.hint(),
        "Boot 7, last: unclean, power was cut or the box reset, launcher restarts 2, undervoltage now"
    );
}

#[test]
fn gpu_events_are_appended_to_gpu_errors_file() {
    let dir = scratch("gpu");
    tv_app::diag::write_gpu_event(&dir, "gpu device lost", "Unknown: vk error\nsecond line");
    tv_app::diag::write_gpu_event(&dir, "uncaptured gpu error", "out of memory");
    let text = std::fs::read_to_string(dir.join("gpu-errors.txt")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("gpu device lost: Unknown: vk error second line"));
    assert!(lines[1].contains("uncaptured gpu error: out of memory"));
}

#[test]
fn a_repeating_gpu_error_is_logged_once_and_then_only_at_powers_of_two() {
    let mut log = tv_app::diag::GpuErrorLog::default();
    let text = "Validation Error in create_texture label lumina_video_plane";
    let logged = (0..5000).filter_map(|_| log.admit(text)).count();
    assert_eq!(logged, 4);
    assert!(log.admit("out of memory").is_some());
}

#[test]
fn system_info_without_files_says_unknown() {
    let info = SystemInfo::read(
        Some(Path::new("/nonexistent/tvbench")),
        None,
        Path::new("/nonexistent"),
    );
    assert_eq!(info.uptime_label(), "Unknown");
    assert_eq!(info.launcher_restarts, 0);
    assert_eq!(
        info.hint(),
        "Boot unknown, last: unknown, launcher restarts 0, power unknown"
    );
}
