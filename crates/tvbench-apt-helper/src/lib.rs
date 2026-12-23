pub mod apt;
pub mod request;
#[cfg(unix)]
pub mod run;
pub mod status;

pub fn require_root(euid: u32) -> Result<(), String> {
    if euid == 0 {
        Ok(())
    } else {
        Err(format!(
            "tvbench-apt-helper must run as root, not user {euid}"
        ))
    }
}
