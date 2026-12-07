use std::fs::File;
use std::io::Read;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use tv_core::input::Event;
use tv_core::remote::{EvdevDecoder, InputDevice, RECORD_LEN, parse_proc_devices};

pub struct DeviceInput {
    rx: Receiver<Event>,
}

impl DeviceInput {
    pub fn start() -> DeviceInput {
        let (tx, rx) = channel();
        let tx2 = tx.clone();
        thread::spawn(move || watch(tx2));
        DeviceInput { rx }
    }

    pub fn drain(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

fn watch(tx: Sender<Event>) {
    let mut open: Vec<String> = Vec::new();
    loop {
        let text = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
        for dev in parse_proc_devices(&text) {
            if !dev.is_remote_or_keyboard() || open.contains(&dev.event) {
                continue;
            }
            match File::open(dev.path()) {
                Ok(f) => {
                    open.push(dev.event.clone());
                    let tx = tx.clone();
                    thread::spawn(move || read_device(dev, f, tx));
                }
                Err(e) => log::debug!("input {}: {e}", dev.path()),
            }
        }
        thread::sleep(Duration::from_secs(3));
    }
}

fn read_device(dev: InputDevice, mut f: File, tx: Sender<Event>) {
    log::info!("reading input device {} ({})", dev.path(), dev.name);
    let mut decoder = EvdevDecoder::new();
    let mut buf = [0u8; RECORD_LEN];
    while f.read_exact(&mut buf).is_ok() {
        for ev in decoder.feed_record(&buf) {
            if tx.send(ev).is_err() {
                return;
            }
        }
    }
    log::info!("input device {} gone", dev.path());
}
