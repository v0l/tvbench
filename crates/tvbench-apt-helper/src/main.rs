#[cfg(not(unix))]
fn main() {
    eprintln!("tvbench-apt-helper only runs on the Debian image");
    std::process::exit(2);
}

#[cfg(unix)]
fn main() {
    use tvbench_apt_helper::require_root;
    use tvbench_apt_helper::run::{Config, handle};

    if let Err(e) = require_root(euid()) {
        eprintln!("tvbench-apt-helper: {e}");
        std::process::exit(2);
    }
    let cfg = Config::system();
    let status = handle(&cfg);
    eprintln!(
        "tvbench-apt-helper: {} {:?} exit {:?}",
        status.action, status.state, status.exit_code
    );
}

#[cfg(unix)]
fn euid() -> u32 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Uid:"))
                .and_then(|l| l.split_whitespace().nth(1).map(str::to_string))
        })
        .and_then(|v| v.parse().ok())
        .unwrap_or(u32::MAX)
}
