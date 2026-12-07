use std::fs::File;
use std::io::Read;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use tv_core::input::Event;
use tv_core::input::KeyName;
use tv_core::remote::{Dedup, EvdevDecoder, InputDevice, RECORD_LEN, Source, parse_proc_devices};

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

pub trait EventSource {
    fn drain(&self) -> Vec<Event>;
}

impl EventSource for DeviceInput {
    fn drain(&self) -> Vec<Event> {
        DeviceInput::drain(self)
    }
}

pub fn devices_wanted(kiosk: bool, evdev: bool) -> bool {
    kiosk || evdev
}

pub struct InputRouter {
    source: Option<Box<dyn EventSource>>,
    dedup: Dedup,
}

impl InputRouter {
    pub fn new(source: Option<Box<dyn EventSource>>) -> InputRouter {
        InputRouter {
            source,
            dedup: Dedup::new(),
        }
    }

    pub fn from_env(kiosk: bool, evdev: bool) -> InputRouter {
        let source = devices_wanted(kiosk, evdev)
            .then(|| Box::new(DeviceInput::start()) as Box<dyn EventSource>);
        InputRouter::new(source)
    }

    pub fn reads_devices(&self) -> bool {
        self.source.is_some()
    }

    pub fn window_key(&mut self, key: KeyName, down: bool, repeat: bool, at: f32) -> bool {
        self.dedup.accept(Source::Window, key, down, repeat, at)
    }

    pub fn poll(&mut self, at: f32) -> Vec<Event> {
        let Some(source) = &self.source else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for ev in source.drain() {
            let pass = match &ev {
                Event::Key {
                    key, down, repeat, ..
                } => self.dedup.accept(Source::Device, *key, *down, *repeat, at),
                _ => true,
            };
            if pass {
                out.push(ev);
            }
        }
        out
    }
}

fn watch(tx: Sender<Event>) {
    watch_paths(
        "/proc/bus/input/devices".into(),
        "/dev/input".into(),
        Duration::from_secs(3),
        tx,
    );
}

pub fn watch_paths(proc_devices: String, dev_dir: String, every: Duration, tx: Sender<Event>) {
    let mut open: Vec<String> = Vec::new();
    loop {
        let text = std::fs::read_to_string(&proc_devices).unwrap_or_default();
        for dev in parse_proc_devices(&text) {
            if !dev.is_remote_or_keyboard() || open.contains(&dev.event) {
                continue;
            }
            let path = dev.path_in(&dev_dir);
            match File::open(&path) {
                Ok(f) => {
                    open.push(dev.event.clone());
                    let tx = tx.clone();
                    thread::spawn(move || read_device(dev, path, f, tx));
                }
                Err(e) => log::warn!("input {path}: {e}"),
            }
        }
        thread::sleep(every);
    }
}

fn read_device(dev: InputDevice, path: String, mut f: File, tx: Sender<Event>) {
    log::info!("reading input device {path} ({})", dev.name);
    let mut decoder = EvdevDecoder::new();
    let mut buf = [0u8; RECORD_LEN];
    while f.read_exact(&mut buf).is_ok() {
        for ev in decoder.feed_record(&buf) {
            if tx.send(ev).is_err() {
                return;
            }
        }
    }
    log::info!("input device {path} gone");
}
