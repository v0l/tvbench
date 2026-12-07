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
