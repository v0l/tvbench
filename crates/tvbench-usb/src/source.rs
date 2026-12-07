use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const RELEASE_URL: &str =
    "https://github.com/v0l/tvbench/releases/latest/download/tvbench-pi5.img";

pub const NO_RELEASE: &str = "no release published yet";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Local(PathBuf),
    Download {
        url: String,
        sha256: Option<String>,
        into: PathBuf,
    },
}

impl Source {
    pub fn release(into: PathBuf) -> Source {
        Source::release_at(RELEASE_URL, into)
    }

    pub fn release_at(url: &str, into: PathBuf) -> Source {
        Source::Download {
            url: url.to_string(),
            sha256: None,
            into,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Source::Local(path) => path.display().to_string(),
            Source::Download { url, .. } => url.clone(),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn file_name(url: &str) -> String {
    let name = url
        .split(['?', '#'])
        .next()
        .and_then(|path| path.rsplit('/').next())
        .unwrap_or("");
    if name.is_empty() {
        "tvbench.img".to_string()
    } else {
        name.to_string()
    }
}

pub fn resolve(
    source: &Source,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<PathBuf, String> {
    match source {
        Source::Local(path) => {
            let meta = fs::metadata(path)
                .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
            if !meta.is_file() || meta.len() == 0 {
                return Err(format!("{} is not an image file", path.display()));
            }
            Ok(path.clone())
        }
        Source::Download { url, sha256, into } => {
            fs::create_dir_all(into).map_err(|err| err.to_string())?;
            let dest = into.join(file_name(url));
            let partial = into.join(format!("{}.part", file_name(url)));
            download(url, &partial, &mut on_progress)?;
            if let Some(expected) = sha256 {
                let got = sha256_file(&partial)?;
                if !got.eq_ignore_ascii_case(expected) {
                    let _ = fs::remove_file(&partial);
                    return Err(format!(
                        "download checksum mismatch: expected {expected}, got {got}"
                    ));
                }
            }
            fs::rename(&partial, &dest).map_err(|err| err.to_string())?;
            Ok(dest)
        }
    }
}

fn download(
    url: &str,
    dest: &Path,
    on_progress: &mut impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(20)))
        .timeout_recv_body(Some(std::time::Duration::from_secs(60)))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|err| match err {
        ureq::Error::StatusCode(404) => NO_RELEASE.to_string(),
        err => format!("download failed: {err}"),
    })?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let mut reader = response.body_mut().as_reader();
    let mut file = File::create(dest).map_err(|err| err.to_string())?;
    let mut buffer = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader
            .read(&mut buffer)
            .map_err(|err| format!("download failed: {err}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n])
            .map_err(|err| err.to_string())?;
        done += n as u64;
        on_progress(done, total);
    }
    file.sync_all().map_err(|err| err.to_string())?;
    if let Some(total) = total
        && total != done
    {
        return Err(format!("download stopped at {done} of {total} bytes"));
    }
    if done == 0 {
        return Err("download was empty".to_string());
    }
    Ok(())
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|err| err.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buffer).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hex(&hasher.finalize()))
}
