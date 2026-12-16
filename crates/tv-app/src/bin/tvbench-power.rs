use std::path::PathBuf;
use std::process::{Command, ExitCode};

use tv_core::nethelper::passwd_entry;
use tv_core::power_request::{REQUEST_DIR, REQUEST_FILE, boot_time, take_request};

fn main() -> ExitCode {
    tv_app::logging::init_console();
    let dir = PathBuf::from(
        std::env::var("TVBENCH_POWER_DIR").unwrap_or_else(|_| REQUEST_DIR.to_string()),
    );
    let passwd =
        std::env::var("TVBENCH_POWER_PASSWD").unwrap_or_else(|_| "/etc/passwd".to_string());
    let mut allowed = vec![0];
    if let Some(o) = std::fs::read_to_string(passwd)
        .ok()
        .and_then(|p| passwd_entry(&p, "tvbench"))
    {
        allowed.push(o.uid);
    }
    let action = match take_request(&dir.join(REQUEST_FILE), &allowed, boot_time()) {
        None => return ExitCode::SUCCESS,
        Some(Err(why)) => {
            log::warn!("power request ignored: {why}");
            return ExitCode::SUCCESS;
        }
        Some(Ok(a)) => a,
    };
    let (program, args) = action.command();
    log::info!(
        "power request {}: {program} {}",
        action.name(),
        args.join(" ")
    );
    match Command::new(program).args(args).status() {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        Ok(s) => {
            log::warn!("{program} exited with {s}");
            ExitCode::FAILURE
        }
        Err(e) => {
            log::warn!("could not run {program}: {e}");
            ExitCode::FAILURE
        }
    }
}
