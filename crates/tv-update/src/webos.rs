use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::version::{Version, is_newer};

pub const APP_ID: &str = "org.tvbench.app";
pub const ARCH: &str = "armv7";

#[derive(Deserialize)]
struct ReleaseJson {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<AssetJson>,
}

#[derive(Deserialize)]
struct AssetJson {
    name: String,
    browser_download_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub ipk_name: String,
    pub ipk_url: String,
    pub sums_url: String,
}

pub fn ipk_name(tag: &str) -> String {
    format!("tvbench-{tag}-webos-{ARCH}.ipk")
}

pub fn parse_feed(current: &str, body: &[u8]) -> Result<Option<Offer>, String> {
    let release: ReleaseJson =
        serde_json::from_slice(body).map_err(|_| "Not a release feed".to_string())?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    if Version::parse(&release.tag_name).is_none() {
        return Err("Bad version in release feed".into());
    }
    let version = release.tag_name.trim_start_matches('v').to_string();
    if !is_newer(current, &version) {
        return Ok(None);
    }
    let wanted = ipk_name(&release.tag_name);
    let find = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.browser_download_url.clone())
    };
    match (find(&wanted), find("SHA256SUMS")) {
        (Some(ipk_url), Some(sums_url)) => Ok(Some(Offer {
            version,
            ipk_name: wanted,
            ipk_url,
            sums_url,
        })),
        _ => Err("The newest release has no webOS package".into()),
    }
}

pub fn parse_sums(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (hash, name) = line.split_once(char::is_whitespace)?;
            let name = name.trim().trim_start_matches('*');
            if hash.len() == 64 && !name.is_empty() {
                Some((name.to_string(), hash.to_ascii_lowercase()))
            } else {
                None
            }
        })
        .collect()
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let digest = Sha256::digest(&bytes);
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub trait Fetch {
    fn download(&self, url: &str, dest: &Path) -> Result<(), String>;
    fn text(&self, url: &str) -> Result<String, String>;
}

pub trait Installer {
    fn install(&self, ipk: &Path) -> Result<(), String>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum ApplyError {
    Download(String),
    MissingHash(String),
    HashMismatch { expected: String, actual: String },
    NoRollback(String),
    Install(String),
    Disk(String),
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApplyError::Download(e) => write!(f, "Download failed: {e}"),
            ApplyError::MissingHash(n) => write!(f, "No checksum for {n}"),
            ApplyError::HashMismatch { .. } => write!(f, "Download does not match its checksum"),
            ApplyError::NoRollback(e) => write!(f, "No way back, update not started: {e}"),
            ApplyError::Install(e) => write!(f, "Install failed, old version kept: {e}"),
            ApplyError::Disk(e) => write!(f, "Cannot write update files: {e}"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub dir: PathBuf,
}

impl Paths {
    pub fn new(data_dir: &Path) -> Paths {
        Paths {
            dir: data_dir.join("update"),
        }
    }

    pub fn new_ipk(&self) -> PathBuf {
        self.dir.join("new.ipk")
    }

    pub fn previous_ipk(&self) -> PathBuf {
        self.dir.join("previous.ipk")
    }

    pub fn installed_ipk(&self) -> PathBuf {
        self.dir.join("installed.ipk")
    }

    pub fn installed_version(&self) -> PathBuf {
        self.dir.join("installed.version")
    }

    pub fn trial(&self) -> PathBuf {
        self.dir.join("trial")
    }

    pub fn started_ok(&self) -> PathBuf {
        self.dir.join("started-ok")
    }
}

fn download_verified(
    fetch: &dyn Fetch,
    ipk_url: &str,
    sums_url: &str,
    name: &str,
    dest: &Path,
) -> Result<(), ApplyError> {
    let _ = fs::remove_file(dest);
    fetch
        .download(ipk_url, dest)
        .map_err(ApplyError::Download)?;
    let sums = fetch.text(sums_url).map_err(ApplyError::Download)?;
    let expected = parse_sums(&sums)
        .remove(name)
        .ok_or_else(|| ApplyError::MissingHash(name.to_string()))?;
    let actual = sha256_file(dest).map_err(ApplyError::Download)?;
    if actual != expected {
        let _ = fs::remove_file(dest);
        return Err(ApplyError::HashMismatch { expected, actual });
    }
    Ok(())
}

fn previous_urls(offer: &Offer, current: &str) -> Option<(String, String, String)> {
    let (prefix, _) = offer.ipk_url.split_once("/download/")?;
    let tag = format!("v{current}");
    let name = ipk_name(&tag);
    Some((
        format!("{prefix}/download/{tag}/{name}"),
        format!("{prefix}/download/{tag}/SHA256SUMS"),
        name,
    ))
}

fn stage_previous(
    fetch: &dyn Fetch,
    paths: &Paths,
    offer: &Offer,
    current: &str,
) -> Result<(), ApplyError> {
    let previous = paths.previous_ipk();
    let _ = fs::remove_file(&previous);
    let cached_for = fs::read_to_string(paths.installed_version()).unwrap_or_default();
    if cached_for.trim() == current && paths.installed_ipk().exists() {
        return fs::copy(paths.installed_ipk(), &previous)
            .map(|_| ())
            .map_err(|e| ApplyError::NoRollback(e.to_string()));
    }
    let (url, sums, name) = previous_urls(offer, current)
        .ok_or_else(|| ApplyError::NoRollback("unknown release address".into()))?;
    download_verified(fetch, &url, &sums, &name, &previous)
        .map_err(|e| ApplyError::NoRollback(e.to_string()))
}

pub fn apply(
    fetch: &dyn Fetch,
    installer: &dyn Installer,
    data_dir: &Path,
    offer: &Offer,
    current: &str,
) -> Result<(), ApplyError> {
    let paths = Paths::new(data_dir);
    fs::create_dir_all(&paths.dir).map_err(|e| ApplyError::Disk(e.to_string()))?;
    download_verified(
        fetch,
        &offer.ipk_url,
        &offer.sums_url,
        &offer.ipk_name,
        &paths.new_ipk(),
    )?;
    stage_previous(fetch, &paths, offer, current)?;
    let _ = fs::remove_file(paths.started_ok());
    fs::write(
        paths.trial(),
        format!("from={current}\nto={}\nstarts=0\n", offer.version),
    )
    .map_err(|e| ApplyError::Disk(e.to_string()))?;
    if let Err(e) = installer.install(&paths.new_ipk()) {
        let _ = fs::remove_file(paths.trial());
        let _ = installer.install(&paths.previous_ipk());
        return Err(ApplyError::Install(e));
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Boot {
    Normal,
    Trial,
    RolledBack,
    RollbackFailed(String),
}

struct Trial {
    to: String,
    starts: u32,
}

fn read_trial(paths: &Paths) -> Option<Trial> {
    let text = fs::read_to_string(paths.trial()).ok()?;
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(str::to_string)
    };
    Some(Trial {
        to: value("to")?,
        starts: value("starts")?.parse().ok()?,
    })
}

pub fn boot_check(data_dir: &Path, current: &str, installer: &dyn Installer) -> Boot {
    let paths = Paths::new(data_dir);
    let Some(trial) = read_trial(&paths) else {
        return Boot::Normal;
    };
    if trial.to != current {
        let _ = fs::remove_file(paths.trial());
        return Boot::Normal;
    }
    if trial.starts == 0 {
        let rewritten = fs::read_to_string(paths.trial())
            .unwrap_or_default()
            .replace("starts=0", "starts=1");
        let _ = fs::write(paths.trial(), rewritten);
        return Boot::Trial;
    }
    match installer.install(&paths.previous_ipk()) {
        Ok(()) => {
            let _ = fs::remove_file(paths.trial());
            let _ = fs::remove_file(paths.new_ipk());
            Boot::RolledBack
        }
        Err(e) => Boot::RollbackFailed(e),
    }
}

pub fn mark_started_ok(data_dir: &Path) -> bool {
    let paths = Paths::new(data_dir);
    let Some(trial) = read_trial(&paths) else {
        return false;
    };
    if fs::write(paths.started_ok(), format!("{}\n", trial.to)).is_err() {
        return false;
    }
    if fs::rename(paths.new_ipk(), paths.installed_ipk()).is_ok() {
        let _ = fs::write(paths.installed_version(), format!("{}\n", trial.to));
    }
    let _ = fs::remove_file(paths.previous_ipk());
    let _ = fs::remove_file(paths.trial());
    true
}
