use std::path::{Path, PathBuf};
use std::process::Command;

use tv_update::webos::{APP_ID, Boot, Fetch, Installer};

pub const FEED_URL: &str = "https://api.github.com/repos/v0l/tvbench/releases/latest";
pub const DEFAULT_DATA_DIR: &str = "/media/developer/tvbench";

pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("TVBENCH_WEBOS_DATA_DIR") {
        return Some(PathBuf::from(dir));
    }
    if cfg!(feature = "desktop") {
        None
    } else {
        Some(PathBuf::from(DEFAULT_DATA_DIR))
    }
}

#[allow(unsafe_code)]
pub fn point_config_dir_at_data_dir() {
    if std::env::var_os(tv_store::paths::CONFIG_DIR_VAR).is_none()
        && let Some(dir) = data_dir()
    {
        unsafe { std::env::set_var(tv_store::paths::CONFIG_DIR_VAR, dir.join("config")) };
    }
    if let Some(server) = crate::webos_host::pulse_server(
        std::env::var("PULSE_SERVER").ok().as_deref(),
        data_dir().is_some() && std::path::Path::new(crate::webos_host::TV_PULSE_SOCKET).exists(),
    ) {
        unsafe { std::env::set_var("PULSE_SERVER", server) };
    }
}

pub fn default_feed() -> Option<String> {
    if cfg!(feature = "desktop") && std::env::var_os("TVBENCH_WEBOS_DATA_DIR").is_none() {
        None
    } else {
        Some(FEED_URL.to_string())
    }
}

pub struct HttpFetch;

impl Fetch for HttpFetch {
    fn download(&self, url: &str, dest: &Path) -> Result<(), String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(600)))
            .build()
            .into();
        let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
        let mut file = std::fs::File::create(dest).map_err(|e| e.to_string())?;
        let mut reader = resp.body_mut().with_config().limit(100 << 20).reader();
        std::io::copy(&mut reader, &mut file).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn text(&self, url: &str) -> Result<String, String> {
        let bytes =
            crate::textures::http_get_bounded(url, std::time::Duration::from_secs(30), 1 << 20)?;
        String::from_utf8(bytes).map_err(|e| e.to_string())
    }
}

pub fn install_args(ipk: &Path) -> Vec<String> {
    let body = format!(
        "{{\"id\":\"{APP_ID}\",\"ipkUrl\":\"{}\",\"subscribe\":false}}",
        ipk.display()
    );
    vec![
        "-n".into(),
        "1".into(),
        "-f".into(),
        "luna://com.webos.appInstallService/dev/install".into(),
        body,
    ]
}

pub struct LunaInstaller;

impl Installer for LunaInstaller {
    fn install(&self, ipk: &Path) -> Result<(), String> {
        log::info!(
            "installing update {}",
            tv_core::redact::file_name(&ipk.to_string_lossy())
        );
        let out = Command::new("luna-send")
            .args(install_args(ipk))
            .output()
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        if out.status.success() && !text.contains("\"returnValue\": false") {
            log::info!("update install accepted");
            Ok(())
        } else {
            log::error!(
                "update install refused: {}",
                text.lines().next().unwrap_or("no reply")
            );
            Err(text
                .lines()
                .next()
                .unwrap_or("install call failed")
                .to_string())
        }
    }
}

pub fn boot_check_at_start(current: &str) -> Option<Boot> {
    let dir = data_dir()?;
    Some(tv_update::webos::boot_check(&dir, current, &LunaInstaller))
}
