use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use tv_core::nethelper::{Helper, HelperSetup, SystemNmcli, passwd_entry};

fn boot_time() -> SystemTime {
    let up = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0);
    SystemTime::now()
        .checked_sub(Duration::from_secs_f64(up))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn main() {
    tv_app::app_log::init_console();
    let dir = PathBuf::from(
        std::env::var("TVBENCH_NET_DIR").unwrap_or_else(|_| "/run/tvbench".to_string()),
    );
    let state = PathBuf::from(
        std::env::var("TVBENCH_NET_STATE")
            .unwrap_or_else(|_| "/run/tvbench-net-pending".to_string()),
    );
    let owner = std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|p| passwd_entry(&p, "tvbench"));
    let mut allowed = vec![0];
    if let Some(o) = &owner {
        allowed.push(o.uid);
    }
    let mut helper = Helper::new(
        HelperSetup {
            dir,
            state,
            allowed_uids: allowed,
            reply_owner: owner,
            boot: boot_time(),
        },
        SystemNmcli::new(),
    );
    helper.start();
    let t0 = Instant::now();
    loop {
        helper.step(t0.elapsed());
        std::thread::sleep(Duration::from_millis(250));
    }
}
