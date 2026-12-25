use std::path::{Path, PathBuf};
use std::time::Duration;

use tv_core::registry::Registry;
use tv_report::{Network, Parts, Received, Sent};

pub const USAGE: &str = "usage: tvbench report [--describe TEXT] [--dry-run DIR] [--to NPUB] [--json]\n       tvbench report open --key-file FILE [--out DIR] [--json]\n       tvbench report viewer FILE";

const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);
const RELAY_TIMEOUT: Duration = Duration::from_secs(6);
const DOWNLOAD_LIMIT: u64 = 64 << 20;
const DEVICE_ID_SHOWN: usize = 8;

pub fn is_report(args: &[String]) -> bool {
    args.first().is_some_and(|a| a == "report")
}

pub type DeviceReport = dyn Fn() -> String + Send + Sync;

pub fn device_text() -> String {
    lumina_video_core::device_report::device_report().text()
}

pub fn parts(
    description: &str,
    config_dir: &Path,
    registry: &Registry,
    device: &DeviceReport,
) -> Parts {
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for entry in registry.entries() {
        match kinds.iter_mut().find(|(kind, _)| *kind == entry.kind) {
            Some((_, n)) => *n += 1,
            None => kinds.push((entry.kind.clone(), 1)),
        }
    }
    kinds.sort();
    let sources = kinds
        .iter()
        .map(|(kind, n)| format!("{kind}: {n}\n"))
        .collect::<String>();
    let data_dir = crate::images::default_cache_dir();
    let mut head = crate::logging::startup_lines(config_dir, &data_dir).join("\n");
    head.push_str("\n\n");
    head.push_str(&device());
    Parts {
        description: description.trim().to_string(),
        device: tv_core::redact::redact_to_share(&head),
        sources,
        logs: logs(&crate::logging::log_dir(config_dir)),
    }
}

fn logs(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = read
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "log"))
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            let text = std::fs::read(&path).ok()?;
            let clean = tv_core::redact::redact_to_share(&String::from_utf8_lossy(&text));
            Some((name, clean.into_bytes()))
        })
        .collect()
}

pub fn preview(parts: &Parts) -> Vec<(String, usize)> {
    parts
        .files()
        .into_iter()
        .map(|(name, bytes)| (name, bytes.len()))
        .collect()
}

pub struct Internet {
    pub server: String,
    pub relays: Vec<String>,
}

impl Internet {
    pub fn real() -> Internet {
        Internet {
            server: tv_report::BLOB_SERVER.to_string(),
            relays: tv_report::relays(),
        }
    }
}

impl Network for Internet {
    fn upload(&self, blob: &[u8], auth: &nostr::prelude::Event) -> Result<String, String> {
        use base64::Engine;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(UPLOAD_TIMEOUT))
            .build()
            .into();
        let token = base64::engine::general_purpose::STANDARD.encode(auth.as_json());
        let mut answer = agent
            .put(format!("{}/upload", self.server))
            .header("Authorization", format!("Nostr {token}"))
            .header("Content-Type", "application/octet-stream")
            .send(blob)
            .map_err(|e| format!("{} did not take the upload: {e}", self.server))?;
        let body: serde_json::Value = answer
            .body_mut()
            .read_json()
            .map_err(|e| format!("{} answered the upload unreadably: {e}", self.server))?;
        body["url"]
            .as_str()
            .map(str::to_string)
            .ok_or(format!("{} gave no address for the upload", self.server))
    }

    fn publish(&self, event: &nostr::prelude::Event) -> Vec<(String, Result<(), String>)> {
        tv_providers::nostr_live::publish_all(&self.relays, event, RELAY_TIMEOUT)
    }

    fn holding(&self, id: nostr::prelude::EventId, among: &[String]) -> Vec<String> {
        let cancel = tv_core::provider::CancelToken::default();
        let filter = nostr::prelude::Filter::new().id(id);
        tv_providers::nostr_live::ask_all(among, &filter, RELAY_TIMEOUT, &cancel)
            .into_iter()
            .filter(|answer| {
                answer
                    .events
                    .as_ref()
                    .is_ok_and(|events| events.iter().any(|e| e.id == id))
            })
            .map(|answer| answer.relay)
            .collect()
    }

    fn wraps(&self, filter: &nostr::prelude::Filter) -> Vec<nostr::prelude::Event> {
        let cancel = tv_core::provider::CancelToken::default();
        tv_providers::nostr_live::ask_all(&self.relays, filter, RELAY_TIMEOUT, &cancel)
            .into_iter()
            .flat_map(|answer| match answer.events {
                Ok(events) => events,
                Err(why) => {
                    log::warn!("report open: {} gave nothing: {why}", answer.relay);
                    Vec::new()
                }
            })
            .collect()
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        crate::textures::http_get_bounded(url, UPLOAD_TIMEOUT, DOWNLOAD_LIMIT)
            .map_err(|e| format!("{url}: {e}"))
    }
}

fn option<'a>(words: &'a [&'a str], name: &str) -> Option<&'a str> {
    words
        .iter()
        .position(|w| *w == name)
        .and_then(|at| words.get(at + 1).copied())
}

fn known(words: &[&str], takes_value: &[&str], flags: &[&str]) -> Result<(), String> {
    let mut at = 0;
    while at < words.len() {
        if takes_value.contains(&words[at]) && at + 1 < words.len() {
            at += 2;
        } else if flags.contains(&words[at]) {
            at += 1;
        } else {
            return Err(USAGE.to_string());
        }
    }
    Ok(())
}

fn sent_text(sent: &Sent, json: bool) -> String {
    if json {
        return format!(
            "{}\n",
            serde_json::json!({
                "sent": true,
                "bytes": sent.bundle_bytes,
                "blob": sent.blob_sha256,
                "relays": sent.kept,
                "lost": sent.lost.iter().map(|(r, why)| format!("{r}: {why}")).collect::<Vec<_>>(),
            })
        );
    }
    let mut out = format!(
        "sent: {} bytes, encrypted, kept by {}\n",
        sent.bundle_bytes,
        sent.kept.join(", ")
    );
    for (relay, why) in &sent.lost {
        out.push_str(&format!("not kept by {relay}: {why}\n"));
    }
    out
}

fn preview_text(parts: &Parts, json: bool) -> String {
    let files = preview(parts);
    if json {
        return format!(
            "{}\n",
            serde_json::json!({
                "sent": false,
                "files": files.iter().map(|(name, bytes)| serde_json::json!({"name": name, "bytes": bytes})).collect::<Vec<_>>(),
            })
        );
    }
    files
        .iter()
        .map(|(name, bytes)| format!("{bytes:>9}  {name}\n"))
        .collect()
}

pub fn run(
    args: &[String],
    config_dir: &Path,
    registry: &Registry,
    device: &DeviceReport,
    net: &dyn Network,
) -> Result<String, String> {
    let words: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    if words.first() == Some(&"open") {
        return open(&words[1..], net);
    }
    if words.first() == Some(&"viewer") {
        return viewer(&words[1..]);
    }
    known(&words, &["--describe", "--dry-run", "--to"], &["--json"])?;
    let json = words.contains(&"--json");
    let parts = parts(
        option(&words, "--describe").unwrap_or(""),
        config_dir,
        registry,
        device,
    );
    if let Some(dir) = option(&words, "--dry-run") {
        parts.write_to(Path::new(dir))?;
        return Ok(preview_text(&parts, json));
    }
    let to = match option(&words, "--to") {
        Some(npub) => nostr::prelude::PublicKey::parse(npub)
            .map_err(|e| format!("{npub} is not a public key: {e}"))?,
        None => tv_report::recipient(),
    };
    let sender = tv_report::sender(&SenderKey(tv_core::store::credentials_at(config_dir)));
    let sent = tv_report::send(&parts, &sender, to, net)?;
    Ok(sent_text(&sent, json))
}

pub struct SenderKey(pub std::sync::Arc<dyn tv_core::registry::CredentialStore>);

impl tv_report::KeyStore for SenderKey {
    fn stored(&self) -> Option<String> {
        self.0.get(tv_report::SENDER_KEY)
    }

    fn store(&self, secret: &str) -> Result<(), String> {
        self.0.set(tv_report::SENDER_KEY, secret)
    }
}

fn viewer(words: &[&str]) -> Result<String, String> {
    let [file] = words else {
        return Err(USAGE.to_string());
    };
    if file.starts_with("--") {
        return Err(USAGE.to_string());
    }
    std::fs::write(file, tv_report::VIEWER_PAGE).map_err(|e| format!("{file}: {e}"))?;
    Ok(format!(
        "{file} written ({} bytes). Open it in a browser and enter the key reports are sent to.\n",
        tv_report::VIEWER_PAGE.len()
    ))
}

fn open(words: &[&str], net: &dyn Network) -> Result<String, String> {
    known(words, &["--key-file", "--out"], &["--json"])?;
    let key_file = option(words, "--key-file").ok_or(USAGE)?;
    let secret =
        std::fs::read_to_string(key_file).map_err(|e| format!("{key_file} not read: {e}"))?;
    let keys = nostr::prelude::Keys::parse(secret.trim())
        .map_err(|e| format!("{key_file} does not hold a key: {e}"))?;
    let out = PathBuf::from(option(words, "--out").unwrap_or("tvbench-reports"));
    let mut lines = Vec::new();
    let mut rows = Vec::new();
    for report in tv_report::receive(&keys, net) {
        match report {
            Ok(Received {
                sent_at,
                from,
                url,
                parts,
            }) => {
                let blob = url.rsplit('/').next().unwrap_or("report");
                let short: String = blob.chars().take(12).collect();
                let device: String = from.chars().take(DEVICE_ID_SHOWN).collect();
                let dir = out.join(format!("{sent_at}-{short}"));
                parts.write_to(&dir)?;
                let said = parts.description.lines().next().unwrap_or("").to_string();
                lines.push(format!("{}  device {device}  {said}", dir.display()));
                rows.push(serde_json::json!({"dir": dir, "sent_at": sent_at, "device": from, "description": parts.description}));
            }
            Err(why) => {
                lines.push(format!("not opened: {why}"));
                rows.push(serde_json::json!({"error": why}));
            }
        }
    }
    if words.contains(&"--json") {
        return Ok(format!("{}\n", serde_json::Value::Array(rows)));
    }
    if lines.is_empty() {
        return Ok("no reports\n".to_string());
    }
    Ok(lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Offline;

    impl Network for Offline {
        fn upload(&self, _: &[u8], _: &nostr::prelude::Event) -> Result<String, String> {
            Err("offline".into())
        }
        fn publish(&self, _: &nostr::prelude::Event) -> Vec<(String, Result<(), String>)> {
            Vec::new()
        }
        fn holding(&self, _: nostr::prelude::EventId, _: &[String]) -> Vec<String> {
            Vec::new()
        }
        fn wraps(&self, _: &nostr::prelude::Filter) -> Vec<nostr::prelude::Event> {
            Vec::new()
        }
        fn download(&self, url: &str) -> Result<Vec<u8>, String> {
            Err(format!("{url}: offline"))
        }
    }

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    fn config_with_a_log(name: &str, log: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tvb-report-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(crate::logging::log_dir(&dir)).unwrap();
        std::fs::write(crate::logging::log_path(&dir), log).unwrap();
        dir
    }

    const SECRETS: [&str; 4] = [
        "CANARYTOKEN123",
        "hunter2canary",
        "10.9.8.7",
        "CANARYBASIC42",
    ];
    const LOG: &str = "sign in http://10.9.8.7:8096/Users?api_key=CANARYTOKEN123 password=hunter2canary\n\
                       open http://user:CANARYBASIC42@10.9.8.7:8096/Videos/a.mkv\n\
                       WARN playback stalled: buffering for 8.0 s at 612 s\n";

    #[test]
    fn a_dry_run_writes_what_would_be_sent_with_every_secret_and_address_removed() {
        let dir = config_with_a_log("dry", LOG);
        let out = dir.join("out");
        let device = || {
            format!(
                "gpu: Test Card\nconfig at /home/somebody/.config at {}",
                SECRETS[2]
            )
        };
        let printed = run(
            &[
                words("report --describe frozen --dry-run"),
                vec![out.display().to_string()],
            ]
            .concat(),
            &dir,
            &Registry::default(),
            &device,
            &Offline,
        )
        .expect("a dry run needs no network");
        for name in [
            tv_report::DESCRIPTION_FILE,
            tv_report::DEVICE_FILE,
            tv_report::SOURCES_FILE,
            "logs/tvbench.log",
        ] {
            assert!(
                printed.contains(name),
                "{name} is not in the preview: {printed}"
            );
            assert!(out.join(name).exists(), "{name} was not written");
        }
        let log = std::fs::read_to_string(out.join("logs/tvbench.log")).unwrap();
        assert!(
            log.contains("buffering for 8.0 s at 612 s"),
            "the useful line stays"
        );
        let device = std::fs::read_to_string(out.join(tv_report::DEVICE_FILE)).unwrap();
        assert!(device.contains("gpu: Test Card"));
        for text in [&log, &device] {
            for secret in SECRETS.iter().chain(&["somebody"]) {
                assert!(!text.contains(secret), "{secret} would be sent");
            }
        }
        assert_eq!(
            std::fs::read_to_string(out.join(tv_report::DESCRIPTION_FILE)).unwrap(),
            "frozen"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_send_with_no_network_fails_with_the_reason_and_unknown_words_get_the_usage() {
        let dir = config_with_a_log("offline", LOG);
        let device = || String::new();
        let registry = Registry::default();
        let why = run(
            &words("report --describe x"),
            &dir,
            &registry,
            &device,
            &Offline,
        )
        .expect_err("nothing was uploaded");
        assert_eq!(why, "offline");
        for bad in [
            "report --bogus",
            "report --dry-run",
            "report open",
            "report open --nope x",
            "report viewer",
            "report viewer --out",
            "report viewer a b",
        ] {
            assert_eq!(
                run(&words(bad), &dir, &registry, &device, &Offline).expect_err(bad),
                USAGE,
                "{bad}"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_viewer_command_writes_the_one_page_and_needs_no_network() {
        let dir = config_with_a_log("viewer", "");
        let file = dir.join("reports.html");
        let said = run(
            &[words("report viewer"), vec![file.display().to_string()]].concat(),
            &dir,
            &Registry::default(),
            &String::new,
            &Offline,
        )
        .expect("written");
        assert!(said.contains("reports.html written"), "{said}");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            tv_report::VIEWER_PAGE
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_device_keeps_one_sender_key_in_its_credential_store_and_never_exports_it() {
        let dir = config_with_a_log("key", "");
        let store = SenderKey(tv_core::store::credentials_at(&dir));
        let first = tv_report::sender(&store);
        let again = tv_report::sender(&SenderKey(tv_core::store::credentials_at(&dir)));
        assert_eq!(
            first.public_key(),
            again.public_key(),
            "the key survives a restart"
        );
        assert!(store.0.get(tv_report::SENDER_KEY).is_some());
        assert!(
            tv_core::store::DEVICE_ONLY_SECRETS.contains(&tv_report::SENDER_KEY),
            "{} would be copied to another device by an export",
            tv_report::SENDER_KEY
        );
        let exported = tv_core::store::export_toml(&dir, true).unwrap();
        assert!(!exported.contains(&first.secret_key().to_secret_hex()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
