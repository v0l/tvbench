use std::io::{Read, Write};

use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use nostr::prelude::*;
use sha2::{Digest, Sha256};

pub const RECIPIENT: &str = "npub1v0lxxxxutpvrelsksy8cdhgfux9l6a42hsj2qzquu2zk7vc9qnkszrqj49";
pub const RECIPIENT_INBOX: &[&str] = &[
    "wss://nos.lol",
    "wss://relay.zap.stream",
    "wss://relay.snort.social",
];
pub const PUBLIC_RELAYS: &[&str] = &[
    "wss://relay.primal.net",
    "wss://relay.damus.io",
    "wss://relay.nos.social",
    "wss://relay.ditto.pub",
    "wss://relay.coinos.io",
    "wss://purplerelay.com",
    "wss://nostr.data.haus",
];
pub const KEPT_BY_AT_LEAST: usize = 2;

pub fn relays() -> Vec<String> {
    RECIPIENT_INBOX
        .iter()
        .chain(PUBLIC_RELAYS)
        .map(|relay| relay.to_string())
        .collect()
}
pub const BLOB_SERVER: &str = "https://nostr.download";

pub const BLOSSOM_AUTH: Kind = Kind::Custom(24242);
pub const FILE_MESSAGE: Kind = Kind::Custom(15);
pub const FILE_TYPE: &str = "application/gzip";
pub const CIPHER: &str = "aes-gcm";
pub const SUBJECT: &str = "tvbench problem report";
const AUTH_LIFETIME_SECS: u64 = 300;
const PUBLISH_ATTEMPTS: usize = 3;

pub const DESCRIPTION_FILE: &str = "description.txt";
pub const DEVICE_FILE: &str = "device.txt";
pub const SOURCES_FILE: &str = "sources.txt";
pub const LOG_FOLDER: &str = "logs";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parts {
    pub description: String,
    pub device: String,
    pub sources: String,
    pub logs: Vec<(String, Vec<u8>)>,
}

impl Parts {
    pub fn files(&self) -> Vec<(String, &[u8])> {
        let mut out = vec![
            (DESCRIPTION_FILE.to_string(), self.description.as_bytes()),
            (DEVICE_FILE.to_string(), self.device.as_bytes()),
            (SOURCES_FILE.to_string(), self.sources.as_bytes()),
        ];
        for (name, bytes) in &self.logs {
            out.push((format!("{LOG_FOLDER}/{name}"), bytes.as_slice()));
        }
        out
    }

    pub fn pack(&self) -> Result<Vec<u8>, String> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        let mut tar = tar::Builder::new(gz);
        for (name, bytes) in self.files() {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, &name, bytes)
                .map_err(|e| format!("{name} not packed: {e}"))?;
        }
        tar.into_inner()
            .and_then(|gz| gz.finish())
            .map_err(|e| format!("bundle not finished: {e}"))
    }

    pub fn unpack(bundle: &[u8]) -> Result<Parts, String> {
        let mut parts = Parts::default();
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bundle));
        let entries = tar.entries().map_err(|e| format!("bundle not read: {e}"))?;
        for entry in entries {
            let mut entry = entry.map_err(|e| format!("bundle entry not read: {e}"))?;
            let name = entry
                .path()
                .map_err(|e| format!("bundle entry has no name: {e}"))?
                .to_string_lossy()
                .into_owned();
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|e| format!("{name} not read: {e}"))?;
            let text = || String::from_utf8_lossy(&bytes).into_owned();
            match name.as_str() {
                DESCRIPTION_FILE => parts.description = text(),
                DEVICE_FILE => parts.device = text(),
                SOURCES_FILE => parts.sources = text(),
                other => {
                    let log = other
                        .strip_prefix(LOG_FOLDER)
                        .map(|n| n.trim_start_matches('/'))
                        .unwrap_or(other);
                    parts.logs.push((log.to_string(), bytes));
                }
            }
        }
        Ok(parts)
    }

    pub fn write_to(&self, dir: &std::path::Path) -> Result<Vec<std::path::PathBuf>, String> {
        let mut written = Vec::new();
        for (name, bytes) in self.files() {
            let safe: std::path::PathBuf = std::path::Path::new(&name)
                .components()
                .filter_map(|c| match c {
                    std::path::Component::Normal(part) => Some(part),
                    _ => None,
                })
                .collect();
            let path = dir.join(safe);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::File::create(&path)
                .and_then(|mut f| f.write_all(bytes))
                .map_err(|e| format!("{} not written: {e}", path.display()))?;
            written.push(path);
        }
        Ok(written)
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    pub blob: Vec<u8>,
    pub key: String,
    pub nonce: String,
    pub blob_sha256: String,
    pub bundle_sha256: String,
}

pub fn seal(bundle: &[u8]) -> Result<Sealed, String> {
    let key = Aes256Gcm::generate_key(OsRng);
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let blob = Aes256Gcm::new(&key)
        .encrypt(&nonce, bundle)
        .map_err(|e| format!("bundle not encrypted: {e}"))?;
    Ok(Sealed {
        blob_sha256: sha256_hex(&blob),
        bundle_sha256: sha256_hex(bundle),
        blob,
        key: hex::encode(key),
        nonce: hex::encode(nonce),
    })
}

pub fn unseal(blob: &[u8], key: &str, nonce: &str) -> Result<Vec<u8>, String> {
    let key = hex::decode(key).map_err(|e| format!("the key is not hex: {e}"))?;
    let nonce = hex::decode(nonce).map_err(|e| format!("the nonce is not hex: {e}"))?;
    if key.len() != 32 || nonce.len() != 12 {
        return Err(format!(
            "a {} byte key and a {} byte nonce, AES-256-GCM takes 32 and 12",
            key.len(),
            nonce.len()
        ));
    }
    Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key))
        .decrypt(Nonce::from_slice(&nonce), blob)
        .map_err(|_| "the blob does not decrypt with this key: wrong key or a changed blob".into())
}

pub trait Network {
    fn upload(&self, blob: &[u8], auth: &Event) -> Result<String, String>;
    fn publish(&self, event: &Event) -> Vec<(String, Result<(), String>)>;
    fn holding(&self, id: EventId, among: &[String]) -> Vec<String>;
    fn wraps(&self, filter: &Filter) -> Vec<Event>;
    fn download(&self, url: &str) -> Result<Vec<u8>, String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub url: String,
    pub bundle_bytes: usize,
    pub blob_sha256: String,
    pub kept: Vec<String>,
    pub lost: Vec<(String, String)>,
}

pub const NOT_KEPT: &str = "said it took the report but does not have it";

fn upload_auth(sender: &Keys, blob_sha256: &str) -> Result<Event, String> {
    let expires = Timestamp::now().as_secs() + AUTH_LIFETIME_SECS;
    EventBuilder::new(BLOSSOM_AUTH, "Upload a problem report")
        .tags([
            Tag::custom("t", ["upload"]),
            Tag::custom("x", [blob_sha256]),
            Tag::custom("expiration", [expires.to_string()]),
        ])
        .finalize(sender)
        .map_err(|e| format!("upload not signed: {e}"))
}

fn file_rumor(
    sender: &Keys,
    recipient: PublicKey,
    url: &str,
    sealed: &Sealed,
    description: &str,
) -> UnsignedEvent {
    UnsignedEvent::new(
        sender.public_key(),
        Timestamp::now(),
        FILE_MESSAGE,
        [
            Tag::public_key(recipient),
            Tag::custom("subject", [SUBJECT]),
            Tag::custom("file-type", [FILE_TYPE]),
            Tag::custom("encryption-algorithm", [CIPHER]),
            Tag::custom("decryption-key", [sealed.key.as_str()]),
            Tag::custom("decryption-nonce", [sealed.nonce.as_str()]),
            Tag::custom("x", [sealed.blob_sha256.as_str()]),
            Tag::custom("ox", [sealed.bundle_sha256.as_str()]),
            Tag::custom("size", [sealed.blob.len().to_string()]),
            Tag::custom("alt", [description]),
        ],
        url,
    )
}

fn publish_until_kept(wrap: &Event, net: &dyn Network) -> (Vec<String>, Vec<(String, String)>) {
    let mut kept: Vec<String> = Vec::new();
    let mut lost: Vec<(String, String)> = Vec::new();
    for attempt in 1..=PUBLISH_ATTEMPTS {
        lost.clear();
        let mut said_yes = Vec::new();
        for (relay, result) in net.publish(wrap) {
            match result {
                Ok(()) => said_yes.push(relay),
                Err(why) => lost.push((relay, why)),
            }
        }
        let holding = net.holding(wrap.id, &said_yes);
        for relay in said_yes {
            if holding.contains(&relay) {
                if !kept.contains(&relay) {
                    kept.push(relay);
                }
            } else {
                lost.push((relay, NOT_KEPT.to_string()));
            }
        }
        lost.retain(|(relay, _)| !kept.contains(relay));
        log::info!(
            "problem report: attempt {attempt}, kept by {} of {} relays",
            kept.len(),
            kept.len() + lost.len()
        );
        if kept.len() >= KEPT_BY_AT_LEAST {
            break;
        }
    }
    (kept, lost)
}

pub const SENDER_KEY: &str = "report.sender";

pub trait KeyStore {
    fn stored(&self) -> Option<String>;
    fn store(&self, secret: &str) -> Result<(), String>;
}

pub fn sender(store: &dyn KeyStore) -> Keys {
    if let Some(keys) = store.stored().and_then(|secret| Keys::parse(&secret).ok()) {
        return keys;
    }
    let keys = Keys::generate();
    match store.store(&keys.secret_key().to_secret_hex()) {
        Ok(()) => log::info!(
            "problem report: this device now reports as {}",
            keys.public_key().to_hex()
        ),
        Err(why) => log::warn!("problem report: sender key not kept, {why}"),
    }
    keys
}

pub fn send(
    parts: &Parts,
    sender: &Keys,
    recipient: PublicKey,
    net: &dyn Network,
) -> Result<Sent, String> {
    let started = std::time::Instant::now();
    let bundle = parts.pack()?;
    let sealed = seal(&bundle)?;
    log::info!(
        "problem report: bundle of {} B in {} parts, uploading",
        bundle.len(),
        parts.files().len()
    );
    let url = net.upload(
        &sealed.blob,
        &upload_auth(&Keys::generate(), &sealed.blob_sha256)?,
    )?;
    let rumor = file_rumor(sender, recipient, &url, &sealed, &parts.description);
    let wrap = GiftWrapBuilder::new(recipient, rumor)
        .finalize(sender)
        .map_err(|e| format!("report not wrapped: {e}"))?;
    let (kept, lost) = publish_until_kept(&wrap, net);
    for (relay, why) in &lost {
        log::warn!("problem report: {relay}: {why}");
    }
    if kept.is_empty() {
        return Err(format!(
            "no relay kept the report: {}",
            lost.iter()
                .map(|(relay, why)| format!("{relay}: {why}"))
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    log::info!(
        "problem report sent in {:.1} s: blob {} kept by {}",
        started.elapsed().as_secs_f32(),
        sealed.blob_sha256,
        kept.join(", ")
    );
    Ok(Sent {
        url,
        bundle_bytes: bundle.len(),
        blob_sha256: sealed.blob_sha256,
        kept,
        lost,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    pub sent_at: u64,
    pub from: String,
    pub url: String,
    pub parts: Parts,
}

fn tag_of<'a>(rumor: &'a UnsignedEvent, name: &str) -> Option<&'a str> {
    rumor
        .tags
        .iter()
        .find(|t| t.kind() == name)
        .and_then(|t| t.content())
}

pub fn receive(recipient: &Keys, net: &dyn Network) -> Vec<Result<Received, String>> {
    let filter = Filter::new()
        .kind(Kind::GiftWrap)
        .pubkey(recipient.public_key());
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for wrap in net.wraps(&filter) {
        if !seen.insert(wrap.id) {
            continue;
        }
        let Ok(gift) = UnwrappedGift::from_gift_wrap(recipient, &wrap) else {
            continue;
        };
        let rumor = gift.rumor;
        if rumor.kind != FILE_MESSAGE || tag_of(&rumor, "subject") != Some(SUBJECT) {
            continue;
        }
        out.push(open_file_message(&rumor, net));
    }
    out.sort_by_key(|r| r.as_ref().map(|r| r.sent_at).unwrap_or(0));
    out
}

fn open_file_message(rumor: &UnsignedEvent, net: &dyn Network) -> Result<Received, String> {
    let url = rumor.content.clone();
    let need = |name: &str| tag_of(rumor, name).ok_or(format!("{url}: the message has no {name}"));
    let (key, nonce, want) = (
        need("decryption-key")?,
        need("decryption-nonce")?,
        need("x")?,
    );
    let blob = net.download(&url)?;
    let got = sha256_hex(&blob);
    if got != want {
        return Err(format!(
            "{url}: the blob hashes to {got}, the message says {want}"
        ));
    }
    let bundle = unseal(&blob, key, nonce)?;
    Ok(Received {
        sent_at: rumor.created_at.as_secs(),
        from: rumor.pubkey.to_hex(),
        url,
        parts: Parts::unpack(&bundle)?,
    })
}

pub const VIEWER_PAGE: &str = include_str!("../viewer/dist/index.html");

pub fn recipient() -> PublicKey {
    PublicKey::parse(RECIPIENT).unwrap_or_else(|e| unreachable!("the recipient key is fixed: {e}"))
}

#[cfg(test)]
mod tests;
