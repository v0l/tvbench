use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};
use tv_update::webos::{
    ApplyError, Boot, Fetch, Installer, Offer, Paths, apply, boot_check, ipk_name, mark_started_ok,
    parse_feed, parse_sums,
};

const BASE: &str = "https://example.org/releases/download";

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

struct FakeFeed {
    files: HashMap<String, Vec<u8>>,
}

impl FakeFeed {
    fn release(tag: &str, ipk: &[u8], sums_hash_of: &[u8]) -> FakeFeed {
        let name = ipk_name(tag);
        let mut files = HashMap::new();
        files.insert(format!("{BASE}/{tag}/{name}"), ipk.to_vec());
        files.insert(
            format!("{BASE}/{tag}/SHA256SUMS"),
            format!("{}  {name}\n", hex(sums_hash_of)).into_bytes(),
        );
        FakeFeed { files }
    }

    fn with(mut self, other: FakeFeed) -> FakeFeed {
        self.files.extend(other.files);
        self
    }
}

impl Fetch for FakeFeed {
    fn download(&self, url: &str, dest: &Path) -> Result<(), String> {
        let bytes = self.files.get(url).ok_or_else(|| format!("404 {url}"))?;
        fs::write(dest, bytes).map_err(|e| e.to_string())
    }

    fn text(&self, url: &str) -> Result<String, String> {
        let bytes = self.files.get(url).ok_or_else(|| format!("404 {url}"))?;
        Ok(String::from_utf8(bytes.clone()).unwrap())
    }
}

struct FakeInstaller {
    installed: RefCell<Vec<Vec<u8>>>,
    fail_on: Option<Vec<u8>>,
}

impl FakeInstaller {
    fn new() -> FakeInstaller {
        FakeInstaller {
            installed: RefCell::new(Vec::new()),
            fail_on: None,
        }
    }

    fn running(&self) -> Option<Vec<u8>> {
        self.installed.borrow().last().cloned()
    }
}

impl Installer for FakeInstaller {
    fn install(&self, ipk: &Path) -> Result<(), String> {
        let bytes = fs::read(ipk).map_err(|e| e.to_string())?;
        if self.fail_on.as_deref() == Some(bytes.as_slice()) {
            return Err("luna returnValue false".into());
        }
        self.installed.borrow_mut().push(bytes);
        Ok(())
    }
}

fn offer(tag: &str) -> Offer {
    let name = ipk_name(tag);
    Offer {
        version: tag.trim_start_matches('v').into(),
        ipk_name: name.clone(),
        ipk_url: format!("{BASE}/{tag}/{name}"),
        sums_url: format!("{BASE}/{tag}/SHA256SUMS"),
    }
}

const OLD: &[u8] = b"old ipk bytes";
const NEW: &[u8] = b"new ipk bytes";

fn world(new_served: &[u8], new_summed: &[u8]) -> FakeFeed {
    FakeFeed::release("v0.2.0", new_served, new_summed).with(FakeFeed::release("v0.1.0", OLD, OLD))
}

#[test]
fn a_download_that_is_cut_short_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let feed = world(&NEW[..5], NEW);
    let installer = FakeInstaller::new();
    let err = apply(&feed, &installer, dir.path(), &offer("v0.2.0"), "0.1.0").unwrap_err();
    assert!(matches!(err, ApplyError::HashMismatch { .. }));
    assert!(installer.installed.borrow().is_empty());
    assert!(!Paths::new(dir.path()).new_ipk().exists());
}

#[test]
fn a_hash_mismatch_never_reaches_the_installer() {
    let dir = tempfile::tempdir().unwrap();
    let feed = world(b"tampered", NEW);
    let installer = FakeInstaller::new();
    let err = apply(&feed, &installer, dir.path(), &offer("v0.2.0"), "0.1.0").unwrap_err();
    assert!(matches!(err, ApplyError::HashMismatch { .. }));
    assert!(installer.installed.borrow().is_empty());
}

#[test]
fn a_missing_download_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let feed = FakeFeed {
        files: HashMap::new(),
    };
    let installer = FakeInstaller::new();
    let err = apply(&feed, &installer, dir.path(), &offer("v0.2.0"), "0.1.0").unwrap_err();
    assert!(matches!(err, ApplyError::Download(_)));
}

#[test]
fn a_name_missing_from_the_sums_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut feed = world(NEW, NEW);
    feed.files.insert(
        format!("{BASE}/v0.2.0/SHA256SUMS"),
        format!("{}  other.ipk\n", hex(NEW)).into_bytes(),
    );
    let installer = FakeInstaller::new();
    let err = apply(&feed, &installer, dir.path(), &offer("v0.2.0"), "0.1.0").unwrap_err();
    assert!(matches!(err, ApplyError::MissingHash(_)));
    assert!(installer.installed.borrow().is_empty());
}

#[test]
fn an_install_failure_keeps_the_old_version() {
    let dir = tempfile::tempdir().unwrap();
    let feed = world(NEW, NEW);
    let mut installer = FakeInstaller::new();
    installer.fail_on = Some(NEW.to_vec());
    let err = apply(&feed, &installer, dir.path(), &offer("v0.2.0"), "0.1.0").unwrap_err();
    assert!(matches!(err, ApplyError::Install(_)));
    assert_eq!(installer.running().as_deref(), Some(OLD));
    assert!(!Paths::new(dir.path()).trial().exists());
}

#[test]
fn no_previous_package_means_no_update() {
    let dir = tempfile::tempdir().unwrap();
    let feed = FakeFeed::release("v0.2.0", NEW, NEW);
    let installer = FakeInstaller::new();
    let err = apply(&feed, &installer, dir.path(), &offer("v0.2.0"), "0.1.0").unwrap_err();
    assert!(matches!(err, ApplyError::NoRollback(_)));
    assert!(installer.installed.borrow().is_empty());
}

#[test]
fn a_new_app_that_crashes_on_start_is_rolled_back() {
    let dir = tempfile::tempdir().unwrap();
    let feed = world(NEW, NEW);
    let installer = FakeInstaller::new();
    apply(&feed, &installer, dir.path(), &offer("v0.2.0"), "0.1.0").unwrap();
    assert_eq!(installer.running().as_deref(), Some(NEW));

    assert_eq!(boot_check(dir.path(), "0.2.0", &installer), Boot::Trial);
    assert_eq!(
        boot_check(dir.path(), "0.2.0", &installer),
        Boot::RolledBack
    );
    assert_eq!(installer.running().as_deref(), Some(OLD));
    assert_eq!(boot_check(dir.path(), "0.1.0", &installer), Boot::Normal);
}

#[test]
fn a_new_app_that_starts_is_kept_and_the_old_package_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let feed = world(NEW, NEW);
    let installer = FakeInstaller::new();
    apply(&feed, &installer, dir.path(), &offer("v0.2.0"), "0.1.0").unwrap();

    assert_eq!(boot_check(dir.path(), "0.2.0", &installer), Boot::Trial);
    assert!(mark_started_ok(dir.path()));
    let paths = Paths::new(dir.path());
    assert!(paths.started_ok().exists());
    assert!(!paths.previous_ipk().exists());
    assert!(!paths.trial().exists());
    assert_eq!(fs::read(paths.installed_ipk()).unwrap(), NEW);
    assert_eq!(boot_check(dir.path(), "0.2.0", &installer), Boot::Normal);
    assert_eq!(installer.running().as_deref(), Some(NEW));
}

#[test]
fn the_installed_package_is_reused_as_the_next_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let installer = FakeInstaller::new();
    let first = world(NEW, NEW);
    apply(&first, &installer, dir.path(), &offer("v0.2.0"), "0.1.0").unwrap();
    boot_check(dir.path(), "0.2.0", &installer);
    mark_started_ok(dir.path());

    let third: &[u8] = b"third ipk bytes";
    let only_new = FakeFeed::release("v0.3.0", third, third);
    apply(&only_new, &installer, dir.path(), &offer("v0.3.0"), "0.2.0").unwrap();
    assert_eq!(
        fs::read(Paths::new(dir.path()).previous_ipk()).unwrap(),
        NEW
    );
    boot_check(dir.path(), "0.3.0", &installer);
    assert_eq!(
        boot_check(dir.path(), "0.3.0", &installer),
        Boot::RolledBack
    );
    assert_eq!(installer.running().as_deref(), Some(NEW));
}

#[test]
fn the_feed_offers_only_a_newer_stable_release_with_a_package() {
    let name = ipk_name("v0.2.0");
    let body = |tag: &str, extra: &str, assets: &[&str]| {
        let list: Vec<String> = assets
            .iter()
            .map(|a| format!("{{\"name\":\"{a}\",\"browser_download_url\":\"{BASE}/{tag}/{a}\"}}"))
            .collect();
        format!(
            "{{\"tag_name\":\"{tag}\"{extra},\"assets\":[{}]}}",
            list.join(",")
        )
    };
    let full = body("v0.2.0", "", &[&name, "SHA256SUMS"]);
    let found = parse_feed("0.1.0", full.as_bytes()).unwrap().unwrap();
    assert_eq!(found.version, "0.2.0");
    assert_eq!(found.ipk_url, format!("{BASE}/v0.2.0/{name}"));

    assert_eq!(parse_feed("0.2.0", full.as_bytes()), Ok(None));
    assert_eq!(parse_feed("0.3.0", full.as_bytes()), Ok(None));
    let pre = body("v0.2.0", ",\"prerelease\":true", &[&name, "SHA256SUMS"]);
    assert_eq!(parse_feed("0.1.0", pre.as_bytes()), Ok(None));
    let no_ipk = body("v0.2.0", "", &["SHA256SUMS"]);
    assert!(parse_feed("0.1.0", no_ipk.as_bytes()).is_err());
    assert!(parse_feed("0.1.0", b"nope").is_err());
}

#[test]
fn sums_lines_parse_with_text_and_binary_markers() {
    let sums = parse_sums(&format!(
        "{}  a.ipk\n{} *b.ipk\njunk\n",
        hex(b"a"),
        hex(b"b")
    ));
    assert_eq!(sums["a.ipk"], hex(b"a"));
    assert_eq!(sums["b.ipk"], hex(b"b"));
    assert_eq!(sums.len(), 2);
}
