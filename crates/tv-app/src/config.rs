use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tv_core::registry::CredentialStore;

pub struct FileCredentials {
    path: PathBuf,
    map: Mutex<HashMap<String, String>>,
    unreadable: bool,
}

impl FileCredentials {
    pub fn open(path: PathBuf) -> FileCredentials {
        let text = fs::read_to_string(&path).ok();
        let parsed: Option<HashMap<String, String>> =
            text.as_deref().and_then(|t| serde_json::from_str(t).ok());
        let unreadable = text.as_deref().is_some_and(|t| !t.trim().is_empty()) && parsed.is_none();
        if unreadable {
            let _ = tv_core::sources::manage::keep_previous(&path);
        }
        FileCredentials {
            path,
            map: Mutex::new(parsed.unwrap_or_default()),
            unreadable,
        }
    }

    fn write(&self) -> Result<(), String> {
        if self.unreadable {
            return Err("credentials.json cannot be read, it was kept as credentials.json.bak and not changed".into());
        }
        let text = serde_json::to_string(&*self.map.lock().unwrap()).map_err(|e| e.to_string())?;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        tv_core::sources::manage::keep_previous(&self.path)?;
        write_private(&self.path, text.as_bytes())
    }
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_extension("tmp");
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|e| e.to_string())
}

impl CredentialStore for FileCredentials {
    fn get(&self, reference: &str) -> Option<String> {
        self.map.lock().unwrap().get(reference).cloned()
    }

    fn set(&self, reference: &str, secret: &str) -> Result<(), String> {
        self.map
            .lock()
            .unwrap()
            .insert(reference.to_string(), secret.to_string());
        self.write()
    }

    fn remove(&self, reference: &str) {
        self.map.lock().unwrap().remove(reference);
        let _ = self.write();
    }
}

thread_local! {
    static DIR_OVERRIDE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

pub fn override_config_dir_on_this_thread(dir: Option<PathBuf>) {
    DIR_OVERRIDE.with(|d| *d.borrow_mut() = dir);
}

pub fn config_dir() -> PathBuf {
    if let Some(d) = DIR_OVERRIDE.with(|d| d.borrow().clone()) {
        return d;
    }
    if let Ok(d) = std::env::var("TVBENCH_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| Path::new(&h).join(".config")))
        .unwrap_or_else(|_| PathBuf::from("/etc"));
    base.join("tvbench")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_round_trip_and_the_file_is_private() {
        let dir = std::env::temp_dir().join(format!("tvb-cred-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("credentials.json");
        let c = FileCredentials::open(path.clone());
        c.set("jf", "user:token").unwrap();
        assert_eq!(c.get("jf").as_deref(), Some("user:token"));
        let again = FileCredentials::open(path.clone());
        assert_eq!(again.get("jf").as_deref(), Some("user:token"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        again.remove("jf");
        assert_eq!(FileCredentials::open(path).get("jf"), None);
        let _ = fs::remove_dir_all(dir);
    }
}
