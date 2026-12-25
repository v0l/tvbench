use std::cell::RefCell;
use std::path::Path;

use nostr::prelude::{Event, EventId, Filter, Keys};
use tv_report::{Network, Parts, relays, send, sender};

#[derive(Default)]
struct Recorder {
    blob: RefCell<Vec<u8>>,
    wrap: RefCell<Option<Event>>,
}

impl Network for Recorder {
    fn upload(&self, blob: &[u8], _auth: &Event) -> Result<String, String> {
        *self.blob.borrow_mut() = blob.to_vec();
        Ok("https://blobs.example/fixture".to_string())
    }

    fn publish(&self, event: &Event) -> Vec<(String, Result<(), String>)> {
        *self.wrap.borrow_mut() = Some(event.clone());
        vec![
            ("wss://a.example".to_string(), Ok(())),
            ("wss://b.example".to_string(), Ok(())),
        ]
    }

    fn holding(&self, _id: EventId, among: &[String]) -> Vec<String> {
        among.to_vec()
    }

    fn wraps(&self, _filter: &Filter) -> Vec<Event> {
        Vec::new()
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        Err(format!("{url}: not served"))
    }
}

struct NoStore;

impl tv_report::KeyStore for NoStore {
    fn stored(&self) -> Option<String> {
        None
    }

    fn store(&self, _secret: &str) -> Result<(), String> {
        Ok(())
    }
}

fn main() -> Result<(), String> {
    let dir = std::env::args().nth(1).ok_or("usage: viewer_fixture DIR")?;
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let parts = Parts {
        description: "Fixture: the picture froze ten minutes into the film".to_string(),
        device: "os: linux\ngpu: Fixture Card\n".to_string(),
        sources: "jellyfin: 1\ntuner: 1\n".to_string(),
        logs: vec![
            (
                "tvbench.log".to_string(),
                "12:00:01 INFO playback started: mkv, resume at 0 s\n"
                    .repeat(40)
                    .into_bytes(),
            ),
            ("tvbench_r1.log".to_string(), b"older log\n".to_vec()),
        ],
    };
    let reader = Keys::generate();
    let device = sender(&NoStore);
    let net = Recorder::default();
    send(&parts, &device, reader.public_key(), &net)?;
    let wrap = net.wrap.borrow().clone().ok_or("no wrap was published")?;
    let files: Vec<serde_json::Value> = parts
        .files()
        .iter()
        .map(|(name, bytes)| serde_json::json!({ "name": name, "bytes": bytes.len() }))
        .collect();
    let write =
        |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).map_err(|e| e.to_string());
    write("wrap.json", wrap.as_json().as_bytes())?;
    write("blob.bin", &net.blob.borrow())?;
    write(
        "expect.json",
        serde_json::json!({
            "reader_secret_hex_for_tests_only": reader.secret_key().to_secret_hex(),
            "device": device.public_key().to_hex(),
            "description": parts.description,
            "files": files,
            "log_line": "12:00:01 INFO playback started: mkv, resume at 0 s",
        })
        .to_string()
        .as_bytes(),
    )?;
    write(
        "relays.json",
        serde_json::json!(relays()).to_string().as_bytes(),
    )?;
    println!("fixture written to {}", dir.display());
    Ok(())
}
