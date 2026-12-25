use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use super::*;

#[derive(Clone, Copy)]
enum Relay {
    Keeps,
    Refuses(&'static str),
    Forgets,
    KeepsFrom(usize),
}

#[derive(Default)]
struct FakeNet {
    blobs: RefCell<HashMap<String, Vec<u8>>>,
    events: RefCell<Vec<Event>>,
    relays: Vec<(&'static str, Relay)>,
    publishes: Cell<usize>,
    uploaders: RefCell<Vec<PublicKey>>,
    upload_refused: Option<&'static str>,
}

impl FakeNet {
    fn with_relays(relays: &[(&'static str, Relay)]) -> FakeNet {
        FakeNet {
            relays: relays.to_vec(),
            ..Default::default()
        }
    }

    fn working() -> FakeNet {
        FakeNet::with_relays(&[
            ("wss://a.example", Relay::Keeps),
            ("wss://b.example", Relay::Keeps),
        ])
    }

    fn keeps_now(&self, relay: Relay) -> bool {
        match relay {
            Relay::Keeps => true,
            Relay::KeepsFrom(attempt) => self.publishes.get() >= attempt,
            Relay::Refuses(_) | Relay::Forgets => false,
        }
    }
}

impl Network for FakeNet {
    fn upload(&self, blob: &[u8], auth: &Event) -> Result<String, String> {
        if let Some(why) = self.upload_refused {
            return Err(why.to_string());
        }
        assert_eq!(auth.kind, BLOSSOM_AUTH);
        auth.verify().expect("the upload is signed");
        self.uploaders.borrow_mut().push(auth.pubkey);
        let hash = sha256_hex(blob);
        assert!(
            auth.tags
                .iter()
                .any(|t| t.kind() == "x" && t.content() == Some(hash.as_str())),
            "the upload names the blob it is for"
        );
        let url = format!("https://blobs.example/{hash}");
        self.blobs.borrow_mut().insert(url.clone(), blob.to_vec());
        Ok(url)
    }

    fn publish(&self, event: &Event) -> Vec<(String, Result<(), String>)> {
        event.verify().expect("a wrap is a valid event");
        self.publishes.set(self.publishes.get() + 1);
        if !self.events.borrow().iter().any(|e| e.id == event.id) {
            self.events.borrow_mut().push(event.clone());
        }
        self.relays
            .iter()
            .map(|(relay, kind)| {
                let said = match kind {
                    Relay::Refuses(why) => Err(why.to_string()),
                    _ => Ok(()),
                };
                (relay.to_string(), said)
            })
            .collect()
    }

    fn holding(&self, id: EventId, among: &[String]) -> Vec<String> {
        assert!(self.events.borrow().iter().any(|e| e.id == id));
        self.relays
            .iter()
            .filter(|(relay, kind)| {
                among.iter().any(|asked| asked == relay) && self.keeps_now(*kind)
            })
            .map(|(relay, _)| relay.to_string())
            .collect()
    }

    fn wraps(&self, _filter: &Filter) -> Vec<Event> {
        let mut twice = self.events.borrow().clone();
        twice.extend(self.events.borrow().iter().cloned());
        twice
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        self.blobs
            .borrow()
            .get(url)
            .cloned()
            .ok_or(format!("{url}: 404"))
    }
}

const SAID: &str = "The picture froze ten minutes into the film";
const LOG_LINE: &str = "12:00:01 INFO playback started: mkv, resume at 0 s";

fn parts() -> Parts {
    Parts {
        description: SAID.to_string(),
        device: "tvbench 0.1.2\ngpu: Mali-G52\n".to_string(),
        sources: "jellyfin: 1\ntuner: 1\n".to_string(),
        logs: vec![
            ("tvbench.log".to_string(), LOG_LINE.repeat(400).into_bytes()),
            ("tvbench_r1.log".to_string(), b"older".to_vec()),
        ],
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn a_report_reaches_only_its_recipient_whole() {
    let net = FakeNet::working();
    let me = Keys::generate();
    let sent = send(&parts(), &Keys::generate(), me.public_key(), &net).expect("sent");
    assert_eq!(sent.kept, ["wss://a.example", "wss://b.example"]);
    assert!(sent.lost.is_empty());
    assert_eq!(
        net.publishes.get(),
        1,
        "kept by enough relays the first time"
    );

    let got = receive(&me, &net);
    assert_eq!(
        got.len(),
        1,
        "one report, though the wrap came from two relays"
    );
    let got = got[0].as_ref().expect("opens");
    assert_eq!(got.parts, parts(), "every file arrives byte for byte");
    assert_eq!(got.url, sent.url);

    let stranger = Keys::generate();
    assert!(
        receive(&stranger, &net).is_empty(),
        "another key opens nothing"
    );
}

#[test]
fn nothing_readable_leaves_the_device() {
    let net = FakeNet::working();
    let me = Keys::generate();
    let sent = send(&parts(), &Keys::generate(), me.public_key(), &net).expect("sent");
    let blob = net.blobs.borrow()[&sent.url].clone();
    for secret in [SAID.as_bytes(), LOG_LINE.as_bytes(), b"Mali-G52"] {
        assert!(!contains(&blob, secret), "the stored blob is ciphertext");
    }
    assert_ne!(&blob[..2], &[0x1f, 0x8b], "not a bare gzip file");
    let events = net.events.borrow();
    assert_eq!(events.len(), 1, "one wrap carries the whole report");
    let wrap = &events[0];
    assert_eq!(wrap.kind, Kind::GiftWrap);
    let wire = wrap.as_json();
    for clear in [SAID, sent.url.as_str(), sent.blob_sha256.as_str(), SUBJECT] {
        assert!(!wire.contains(clear), "{clear:?} is readable on the relay");
    }
    assert!(
        wrap.tags
            .iter()
            .any(|t| t.kind() == "p" && t.content() == Some(me.public_key().to_hex().as_str())),
        "the wrap is addressed to the recipient"
    );
}

#[derive(Default)]
struct FakeStore {
    kept: RefCell<Option<String>>,
    read_only: bool,
}

impl KeyStore for FakeStore {
    fn stored(&self) -> Option<String> {
        self.kept.borrow().clone()
    }

    fn store(&self, secret: &str) -> Result<(), String> {
        if self.read_only {
            return Err("read only".into());
        }
        *self.kept.borrow_mut() = Some(secret.to_string());
        Ok(())
    }
}

#[test]
fn a_device_keeps_one_sender_key_and_only_the_recipient_learns_it() {
    let store = FakeStore::default();
    let first = sender(&store);
    assert_eq!(
        sender(&store).public_key(),
        first.public_key(),
        "the key made for the first report is the key of every later one"
    );
    assert_eq!(
        store.kept.borrow().as_deref(),
        Some(first.secret_key().to_secret_hex().as_str())
    );
    assert_ne!(
        sender(&FakeStore::default()).public_key(),
        first.public_key(),
        "another device has another key"
    );

    let net = FakeNet::working();
    let me = Keys::generate();
    send(&parts(), &first, me.public_key(), &net).expect("first");
    send(&parts(), &sender(&store), me.public_key(), &net).expect("second");
    let got = receive(&me, &net);
    assert_eq!(got.len(), 2);
    for report in &got {
        assert_eq!(
            report.as_ref().expect("opens").from,
            first.public_key().to_hex(),
            "the recipient sees both reports came from one device"
        );
    }
    assert_eq!(
        net.blobs.borrow().len(),
        2,
        "the same bundle encrypts to a different blob each time"
    );
    let uploaders = net.uploaders.borrow();
    assert_eq!(uploaders.len(), 2);
    assert_ne!(
        uploaders[0], uploaders[1],
        "each upload is signed by its own one time key"
    );
    assert!(
        !uploaders.contains(&first.public_key()),
        "the blob server cannot tell which device uploaded"
    );
    let device = first.public_key().to_hex();
    let outside: std::collections::HashSet<PublicKey> =
        net.events.borrow().iter().map(|wrap| wrap.pubkey).collect();
    assert_eq!(
        outside.len(),
        2,
        "each wrap is signed by its own one time key"
    );
    for wrap in net.events.borrow().iter() {
        assert!(
            !wrap.as_json().contains(&device),
            "a relay cannot tell which device sent a report"
        );
    }
}

#[test]
fn a_stored_key_that_is_unreadable_or_cannot_be_saved_still_sends() {
    let broken = FakeStore {
        kept: RefCell::new(Some("not a key".to_string())),
        ..Default::default()
    };
    let made = sender(&broken);
    assert_eq!(
        broken.kept.borrow().as_deref(),
        Some(made.secret_key().to_secret_hex().as_str()),
        "an unreadable key is replaced"
    );
    let read_only = FakeStore {
        read_only: true,
        ..Default::default()
    };
    let net = FakeNet::working();
    let me = Keys::generate();
    send(&parts(), &sender(&read_only), me.public_key(), &net).expect("still sent");
    assert_eq!(receive(&me, &net).len(), 1);
}

#[test]
fn a_changed_or_missing_blob_is_refused_by_name() {
    let net = FakeNet::working();
    let me = Keys::generate();
    let sent = send(&parts(), &Keys::generate(), me.public_key(), &net).expect("sent");
    let last = net.blobs.borrow()[&sent.url].len() - 1;
    net.blobs.borrow_mut().get_mut(&sent.url).expect("stored")[last] ^= 1;
    let why = receive(&me, &net).remove(0).expect_err("changed");
    assert!(why.contains("hashes to"), "{why}");

    net.blobs.borrow_mut().clear();
    let why = receive(&me, &net).remove(0).expect_err("gone");
    assert!(why.contains("404"), "{why}");

    let sealed = seal(b"bundle").expect("sealed");
    let other = seal(b"bundle").expect("sealed");
    let why = unseal(&sealed.blob, &other.key, &sealed.nonce).expect_err("wrong key");
    assert!(why.contains("wrong key"), "{why}");
    assert!(unseal(&sealed.blob, "abcd", &sealed.nonce).is_err());
    assert_eq!(
        unseal(&sealed.blob, &sealed.key, &sealed.nonce).expect("opens"),
        b"bundle"
    );
}

#[test]
fn a_relay_that_says_yes_and_keeps_nothing_does_not_count() {
    let me = Keys::generate().public_key();
    let net = FakeNet::with_relays(&[
        ("wss://liar.example", Relay::Forgets),
        (
            "wss://blocked.example",
            Relay::Refuses("blocked: kind unallowed"),
        ),
    ]);
    let why = send(&parts(), &Keys::generate(), me, &net).expect_err("nobody has it");
    assert!(why.starts_with("no relay kept the report"), "{why}");
    assert!(
        why.contains(&format!("wss://liar.example: {NOT_KEPT}")),
        "{why}"
    );
    assert!(
        why.contains("wss://blocked.example: blocked: kind unallowed"),
        "{why}"
    );
    assert_eq!(
        net.publishes.get(),
        PUBLISH_ATTEMPTS,
        "it tried again first"
    );

    let net = FakeNet::with_relays(&[
        ("wss://liar.example", Relay::Forgets),
        ("wss://good.example", Relay::Keeps),
    ]);
    let sent = send(&parts(), &Keys::generate(), me, &net)
        .expect("one relay that really has it is a send");
    assert_eq!(sent.kept, ["wss://good.example"]);
    assert_eq!(
        sent.lost,
        [("wss://liar.example".to_string(), NOT_KEPT.to_string())]
    );
    assert_eq!(
        net.publishes.get(),
        PUBLISH_ATTEMPTS,
        "fewer than {KEPT_BY_AT_LEAST} kept it, so every attempt was used"
    );
}

#[test]
fn a_relay_that_keeps_it_on_a_later_try_counts_once_it_does() {
    let me = Keys::generate().public_key();
    let net = FakeNet::with_relays(&[
        ("wss://slow.example", Relay::KeepsFrom(2)),
        ("wss://good.example", Relay::Keeps),
        ("wss://down.example", Relay::Refuses("connection timed out")),
    ]);
    let sent = send(&parts(), &Keys::generate(), me, &net).expect("sent");
    assert_eq!(sent.kept, ["wss://good.example", "wss://slow.example"]);
    assert_eq!(
        sent.lost,
        [(
            "wss://down.example".to_string(),
            "connection timed out".to_string()
        )]
    );
    assert_eq!(
        net.publishes.get(),
        2,
        "it stops once enough relays have it"
    );
    assert_eq!(
        net.events.borrow().len(),
        1,
        "the same wrap is sent again, not a new one"
    );
}

#[test]
fn nothing_is_published_when_the_upload_fails() {
    let me = Keys::generate().public_key();
    let net = FakeNet {
        upload_refused: Some("413 too large"),
        ..FakeNet::working()
    };
    assert_eq!(
        send(&parts(), &Keys::generate(), me, &net).expect_err("no upload"),
        "413 too large"
    );
    assert!(net.events.borrow().is_empty());
}

#[test]
fn a_bundle_unpacks_to_named_files_and_stays_inside_its_folder() {
    let bundle = parts().pack().expect("packed");
    assert!(bundle.len() < LOG_LINE.len() * 400, "logs are compressed");
    assert_eq!(Parts::unpack(&bundle).expect("unpacked"), parts());

    let dir = std::env::temp_dir().join(format!("tv-report-test-{}", std::process::id()));
    let mut escaping = parts();
    escaping
        .logs
        .push(("../../outside.log".to_string(), b"x".to_vec()));
    let written = escaping.write_to(&dir).expect("written");
    assert_eq!(written.len(), 6);
    for path in &written {
        assert!(path.starts_with(&dir), "{} left the folder", path.display());
    }
    assert_eq!(
        std::fs::read_to_string(dir.join(DESCRIPTION_FILE)).expect("read"),
        SAID
    );
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn the_viewer_page_is_one_file_that_asks_the_relays_the_app_publishes_to() {
    assert!(VIEWER_PAGE.starts_with("<!doctype html>"));
    for outside in [
        "<script src=",
        "<link rel=\"stylesheet\"",
        "<script type=\"module\" crossorigin src=",
    ] {
        assert!(
            !VIEWER_PAGE.contains(outside),
            "the page loads something beside itself: {outside}"
        );
    }
    for relay in relays() {
        assert!(
            VIEWER_PAGE.contains(&relay),
            "{relay} is published to but the page does not ask it: rebuild viewer/dist"
        );
    }
    for shared in [
        SUBJECT,
        DESCRIPTION_FILE,
        BLOB_SERVER.trim_start_matches("https://"),
    ] {
        assert!(
            VIEWER_PAGE.contains(shared),
            "the page does not know {shared}"
        );
    }
    let listed: Vec<String> =
        serde_json::from_str(include_str!("../viewer/src/fixture/relays.json")).expect("a list");
    assert_eq!(listed, relays(), "viewer/src/fixture/relays.json is stale");
}

#[test]
fn the_fixed_recipient_and_the_relay_list_are_well_formed() {
    assert_eq!(
        recipient().to_hex(),
        "63fe6318dc58583cfe16810f86dd09e18bfd76aabc24a0081ce2856f330504ed"
    );
    let all = relays();
    assert!(all.len() >= RECIPIENT_INBOX.len() + KEPT_BY_AT_LEAST);
    let distinct: std::collections::HashSet<&String> = all.iter().collect();
    assert_eq!(distinct.len(), all.len(), "no relay is listed twice");
    for wanted in ["wss://relay.primal.net", "wss://relay.damus.io"] {
        assert!(all.iter().any(|r| r == wanted), "{wanted} is on the list");
    }
    for relay in &all {
        RelayUrl::parse(relay).expect("a relay address");
    }
}
