#[cfg(feature = "os")]
use std::fs::File;
#[cfg(feature = "os")]
use std::io::Read;
#[cfg(feature = "os")]
use std::sync::mpsc::{Receiver, Sender, channel};
#[cfg(feature = "os")]
use std::thread;
#[cfg(feature = "os")]
use std::time::Duration;

use glass_bench_core::input::Event;
use glass_bench_core::input::{KeyName, Mods};
use tv_core::remote::{Dedup, Source};
#[cfg(feature = "os")]
use tv_core::remote::{
    EV_KEY, EvdevDecoder, InputDevice, PowerHold, RECORD_LEN, parse_proc_devices, parse_record,
};

#[cfg(feature = "os")]
pub struct DeviceInput {
    rx: Receiver<Event>,
}

#[cfg(feature = "os")]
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

#[cfg(feature = "os")]
impl EventSource for DeviceInput {
    fn drain(&self) -> Vec<Event> {
        DeviceInput::drain(self)
    }
}

pub fn devices_wanted(kiosk: bool, evdev: bool) -> bool {
    kiosk || evdev
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Window,
    Device,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnerFacts {
    pub has_devices: bool,
    pub direct_display: bool,
    pub window_focused: bool,
    pub window_keys_seen: bool,
}

pub fn keyboard_owner(f: OwnerFacts) -> Owner {
    if f.direct_display {
        return Owner::Device;
    }
    if !f.has_devices {
        return Owner::Window;
    }
    if f.window_focused || f.window_keys_seen {
        Owner::Window
    } else {
        Owner::Device
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextSource {
    Key,
    Commit,
}

pub struct InputRouter {
    source: Option<Box<dyn EventSource>>,
    dedup: Dedup,
    direct_display: bool,
    window_focused: bool,
    window_keys_seen: bool,
    pending_text: Option<(TextSource, String)>,
}

impl InputRouter {
    pub fn new(source: Option<Box<dyn EventSource>>) -> InputRouter {
        InputRouter {
            source,
            dedup: Dedup::new(),
            direct_display: false,
            window_focused: false,
            window_keys_seen: false,
            pending_text: None,
        }
    }

    pub fn direct(source: Option<Box<dyn EventSource>>) -> InputRouter {
        let mut r = InputRouter::new(source);
        r.direct_display = true;
        r
    }

    pub fn owner(&self) -> Owner {
        keyboard_owner(OwnerFacts {
            has_devices: self.source.is_some(),
            direct_display: self.direct_display,
            window_focused: self.window_focused,
            window_keys_seen: self.window_keys_seen,
        })
    }

    pub fn window_focus(&mut self, focused: bool) {
        self.window_focused = focused;
        if !focused {
            self.window_keys_seen = false;
        }
    }

    pub fn end_turn(&mut self) {
        self.pending_text = None;
    }

    fn claim_text(&mut self, from: TextSource, text: &str) -> bool {
        match self.pending_text.take() {
            Some((s, t)) if s != from && t == text => false,
            _ => {
                self.pending_text = Some((from, text.to_string()));
                true
            }
        }
    }

    pub fn ime_commit(&mut self, text: &str) -> bool {
        self.claim_text(TextSource::Commit, text)
    }

    pub fn window_keyboard(
        &mut self,
        key: KeyName,
        down: bool,
        repeat: bool,
        mods: Mods,
        text: Option<&str>,
        at: f32,
    ) -> Vec<Event> {
        self.window_keys_seen = true;
        if !self.window_key(key, down, repeat, at) {
            return Vec::new();
        }
        let mut out = vec![Event::Key {
            key,
            down,
            mods,
            repeat,
        }];
        let printable = !matches!(
            key,
            KeyName::Enter | KeyName::Escape | KeyName::Backspace | KeyName::Tab | KeyName::Delete
        );
        if down
            && printable
            && !mods.ctrl
            && !mods.alt
            && let Some(t) = text
            && !t.is_empty()
            && self.claim_text(TextSource::Key, t)
        {
            out.push(Event::Text(t.to_string()));
        }
        out
    }

    #[cfg(feature = "os")]
    pub fn from_env(kiosk: bool, evdev: bool) -> InputRouter {
        let source = devices_wanted(kiosk, evdev)
            .then(|| Box::new(DeviceInput::start()) as Box<dyn EventSource>);
        InputRouter::new(source)
    }

    #[cfg(not(feature = "os"))]
    pub fn from_env(_kiosk: bool, _evdev: bool) -> InputRouter {
        InputRouter::new(None)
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
        let window_owns = keyboard_owner(OwnerFacts {
            has_devices: true,
            direct_display: self.direct_display,
            window_focused: self.window_focused,
            window_keys_seen: self.window_keys_seen,
        }) == Owner::Window;
        let mut out = Vec::new();
        for ev in source.drain() {
            let pass = match &ev {
                Event::Key {
                    key, down, repeat, ..
                } => {
                    if window_owns && *repeat {
                        false
                    } else {
                        self.dedup.accept(Source::Device, *key, *down, *repeat, at)
                    }
                }
                Event::Text(_) => !window_owns,
                _ => true,
            };
            if pass {
                out.push(ev);
            }
        }
        out
    }
}

#[cfg(feature = "os")]
fn watch(tx: Sender<Event>) {
    watch_paths(
        "/proc/bus/input/devices".into(),
        "/dev/input".into(),
        Duration::from_secs(3),
        tx,
    );
}

#[cfg(feature = "os")]
pub fn watch_paths(proc_devices: String, dev_dir: String, every: Duration, tx: Sender<Event>) {
    let mut open: Vec<String> = Vec::new();
    let (ended_tx, ended_rx) = std::sync::mpsc::channel::<String>();
    loop {
        while let Ok(gone) = ended_rx.try_recv() {
            open.retain(|e| *e != gone);
        }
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
                    let ended = ended_tx.clone();
                    thread::spawn(move || {
                        let event = dev.event.clone();
                        pump_evdev_events(dev, path, f, tx);
                        let _ = ended.send(event);
                    });
                }
                Err(e) => log::warn!("input {path}: {e}"),
            }
        }
        thread::sleep(every);
    }
}

#[cfg(feature = "os")]
fn pump_evdev_events(dev: InputDevice, path: String, mut f: File, tx: Sender<Event>) {
    log::info!("reading input device {path} ({})", dev.name);
    let mut decoder = EvdevDecoder::new();
    let mut hold = PowerHold::default();
    let started = std::time::Instant::now();
    let mut buf = [0u8; RECORD_LEN];
    while f.read_exact(&mut buf).is_ok() {
        if let Some((EV_KEY, code, value)) = parse_record(&buf)
            && hold.feed(code, value, started.elapsed().as_secs_f32())
        {
            crate::view_power::ask_for_menu();
        }
        for ev in decoder.feed_record(&buf) {
            if tx.send(ev).is_err() {
                return;
            }
            crate::wake::notify();
        }
    }
    log::info!("input device {path} gone");
}
