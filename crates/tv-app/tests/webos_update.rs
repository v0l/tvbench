use std::path::Path;
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use tv_app::updates::{Status, UpdateCheck};
use tv_update::webos::{Fetch, Installer};

const BASE: &str = "https://example.org/dl";

struct Feed {
    ipk: Vec<u8>,
}

fn hex(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn running_tag() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

impl Fetch for Feed {
    fn download(&self, url: &str, dest: &Path) -> Result<(), String> {
        let body = if url.contains(&running_tag()) {
            b"old".to_vec()
        } else {
            self.ipk.clone()
        };
        std::fs::write(dest, body).map_err(|e| e.to_string())
    }

    fn text(&self, url: &str) -> Result<String, String> {
        if url.ends_with("SHA256SUMS") {
            let running = running_tag();
            let (tag, body): (&str, &[u8]) = if url.contains(&running) {
                (&running, b"old")
            } else {
                ("v99.0.0", b"new")
            };
            return Ok(format!("{}  tvbench-{tag}-webos-armv7.ipk\n", hex(body)));
        }
        Ok(format!(
            "{{\"tag_name\":\"v99.0.0\",\"assets\":[{{\"name\":\"tvbench-v99.0.0-webos-armv7.ipk\",\"browser_download_url\":\"{BASE}/download/v99.0.0/tvbench-v99.0.0-webos-armv7.ipk\"}},{{\"name\":\"SHA256SUMS\",\"browser_download_url\":\"{BASE}/download/v99.0.0/SHA256SUMS\"}}]}}"
        ))
    }
}

#[derive(Default)]
struct Recorder(Mutex<Vec<Vec<u8>>>);

impl Installer for Recorder {
    fn install(&self, ipk: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(std::fs::read(ipk).unwrap());
        Ok(())
    }
}

fn settle(u: &mut UpdateCheck, until: impl Fn(&Status) -> bool) {
    tv_wait::until("the update status", || {
        u.poll();
        until(&u.status)
    });
}

#[test]
fn settings_row_offers_confirms_and_installs() {
    let dir = tempfile::tempdir().unwrap();
    let installer = Arc::new(Recorder::default());
    let mut u = UpdateCheck::webos(
        "https://example.org/feed".into(),
        dir.path().to_path_buf(),
        Arc::new(Feed {
            ipk: b"new".to_vec(),
        }),
        installer.clone(),
    );
    u.press().unwrap();
    settle(&mut u, |s| matches!(s, Status::Available(_)));
    assert_eq!(u.status, Status::Available("99.0.0".into()));
    assert_eq!(u.value_label(), "Update available");

    u.press().unwrap();
    assert_eq!(u.status, Status::Confirm("99.0.0".into()));
    assert!(installer.0.lock().unwrap().is_empty());

    u.press().unwrap();
    settle(&mut u, |s| {
        !matches!(s, Status::Installing(_)) || installer.0.lock().unwrap().len() == 1
    });
    assert_eq!(installer.0.lock().unwrap().as_slice(), &[b"new".to_vec()]);
}

#[test]
fn a_bad_download_shows_failed_and_installs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let installer = Arc::new(Recorder::default());
    let mut u = UpdateCheck::webos(
        "https://example.org/feed".into(),
        dir.path().to_path_buf(),
        Arc::new(Feed {
            ipk: b"tampered".to_vec(),
        }),
        installer.clone(),
    );
    u.press().unwrap();
    settle(&mut u, |s| matches!(s, Status::Available(_)));
    u.press().unwrap();
    u.press().unwrap();
    settle(&mut u, |s| matches!(s, Status::Failed(_)));
    assert!(matches!(u.status, Status::Failed(_)));
    assert!(installer.0.lock().unwrap().is_empty());
}

#[test]
fn only_a_platform_that_hands_in_a_data_dir_has_one_and_a_feed() {
    if std::env::var_os("TVBENCH_WEBOS_DATA_DIR").is_some() {
        return;
    }
    assert_eq!(tv_app::webos_update::data_dir(), None);
    assert_eq!(tv_app::webos_update::default_feed(), None);
    tv_app::webos_update::provide_data_dir();
    assert_eq!(
        tv_app::webos_update::data_dir().unwrap(),
        std::path::Path::new(tv_app::webos_update::DEFAULT_DATA_DIR)
    );
    assert_eq!(
        tv_app::webos_update::default_feed().as_deref(),
        Some(tv_app::webos_update::FEED_URL)
    );
}

#[test]
#[allow(unsafe_code)]
fn the_config_directory_follows_the_data_directory_before_the_log_opens() {
    unsafe {
        std::env::remove_var(tv_store::paths::CONFIG_DIR_VAR);
        std::env::set_var("TVBENCH_WEBOS_DATA_DIR", "/tmp/tvbench-webos-data");
    }
    tv_app::webos_update::point_config_dir_at_data_dir();
    assert_eq!(
        std::path::PathBuf::from(std::env::var(tv_store::paths::CONFIG_DIR_VAR).unwrap()),
        std::path::Path::new("/tmp/tvbench-webos-data/config")
    );
}
