use glass_bench_core::input::{Event, KeyName, Mods};

pub const EV_KEY: u16 = 1;
pub const RECORD_LEN: usize = 24;

pub fn parse_record(bytes: &[u8]) -> Option<(u16, u16, i32)> {
    if bytes.len() < RECORD_LEN {
        return None;
    }
    let kind = u16::from_le_bytes([bytes[16], bytes[17]]);
    let code = u16::from_le_bytes([bytes[18], bytes[19]]);
    let value = i32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((kind, code, value))
}

pub fn evdev_key(code: u16) -> Option<KeyName> {
    Some(match code {
        1 | 158 | 174 => KeyName::Escape,
        14 => KeyName::Backspace,
        15 => KeyName::Tab,
        28 | 96 | 352 | 353 => KeyName::Enter,
        57 => KeyName::Space,
        61 | 398 => KeyName::DebugOverlay,
        87 => KeyName::F11,
        358 => KeyName::Info,
        102 | 172 | 618 => KeyName::Home,
        103 => KeyName::Up,
        104 | 402 => KeyName::PageUp,
        105 => KeyName::Left,
        106 => KeyName::Right,
        107 => KeyName::End,
        108 => KeyName::Down,
        109 | 403 => KeyName::PageDown,
        111 => KeyName::Delete,
        119 => KeyName::Pause,
        164 => KeyName::PlayPause,
        166 => KeyName::Stop,
        168 => KeyName::Rewind,
        207 => KeyName::Play,
        208 => KeyName::FastForward,
        399 => KeyName::Green,
        400 => KeyName::Yellow,
        401 => KeyName::Blue,
        _ => return printable(code).map(KeyName::Char),
    })
}

fn printable(code: u16) -> Option<char> {
    let pick = |row: &str, first: u16| row.chars().nth((code - first) as usize);
    match code {
        2..=11 => pick("1234567890", 2),
        16..=25 => pick("qwertyuiop", 16),
        30..=38 => pick("asdfghjkl", 30),
        44..=50 => pick("zxcvbnm", 44),
        51 => Some(','),
        52 => Some('.'),
        53 => Some('/'),
        _ => None,
    }
}

pub fn cec_key(code: u8) -> Option<KeyName> {
    Some(match code {
        0x00 => KeyName::Enter,
        0x01 => KeyName::Up,
        0x02 => KeyName::Down,
        0x03 => KeyName::Left,
        0x04 => KeyName::Right,
        0x09 => KeyName::Home,
        0x35 => KeyName::Info,
        0x0d => KeyName::Escape,
        0x30 => KeyName::PageUp,
        0x31 => KeyName::PageDown,
        0x44 => KeyName::Play,
        0x45 => KeyName::Stop,
        0x46 => KeyName::Pause,
        0x48 => KeyName::Rewind,
        0x49 => KeyName::FastForward,
        0x72 => KeyName::DebugOverlay,
        _ => return None,
    })
}

pub fn cec_event(code: u8, down: bool) -> Option<Event> {
    cec_key(code).map(|key| Event::Key {
        key,
        down,
        mods: Mods::default(),
        repeat: false,
    })
}

#[derive(Default)]
pub struct EvdevDecoder {
    mods: Mods,
}

impl EvdevDecoder {
    pub fn new() -> EvdevDecoder {
        EvdevDecoder::default()
    }

    pub fn feed(&mut self, kind: u16, code: u16, value: i32) -> Vec<Event> {
        if kind != EV_KEY || !(0..=2).contains(&value) {
            return Vec::new();
        }
        let down = value != 0;
        match code {
            42 | 54 => {
                self.mods.shift = down;
                return Vec::new();
            }
            29 | 97 => {
                self.mods.ctrl = down;
                return Vec::new();
            }
            56 | 100 => {
                self.mods.alt = down;
                return Vec::new();
            }
            _ => {}
        }
        let Some(key) = evdev_key(code) else {
            return Vec::new();
        };
        let repeat = value == 2;
        let mut out = vec![Event::Key {
            key,
            down,
            mods: self.mods,
            repeat,
        }];
        if down && !self.mods.ctrl && !self.mods.alt {
            match key {
                KeyName::Char(c) => {
                    let c = if self.mods.shift {
                        c.to_uppercase().next().unwrap_or(c)
                    } else {
                        c
                    };
                    out.push(Event::Text(c.to_string()));
                }
                KeyName::Space => out.push(Event::Text(" ".into())),
                _ => {}
            }
        }
        out
    }

    pub fn feed_record(&mut self, bytes: &[u8]) -> Vec<Event> {
        match parse_record(bytes) {
            Some((kind, code, value)) => self.feed(kind, code, value),
            None => Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Window,
    Device,
}

pub const DEDUP_SECS: f32 = 0.05;

#[derive(Default)]
pub struct Dedup {
    last: Option<(Source, KeyName, bool, f32)>,
}

impl Dedup {
    pub fn new() -> Dedup {
        Dedup::default()
    }

    pub fn accept(
        &mut self,
        source: Source,
        key: KeyName,
        down: bool,
        repeat: bool,
        now: f32,
    ) -> bool {
        if repeat {
            return true;
        }
        if let Some((s, k, d, t)) = self.last
            && s != source
            && k == key
            && d == down
            && now - t < DEDUP_SECS
        {
            return false;
        }
        self.last = Some((source, key, down, now));
        true
    }
}

pub const KEY_POWER: u16 = 116;
pub const KEY_MENU: u16 = 139;
pub const POWER_HOLD_SECS: f32 = 0.8;

#[derive(Default)]
pub struct PowerHold {
    down_at: Option<f32>,
    fired: bool,
}

impl PowerHold {
    pub fn is_power_key(code: u16) -> bool {
        code == KEY_POWER || code == KEY_MENU
    }

    pub fn feed(&mut self, code: u16, value: i32, now: f32) -> bool {
        if !Self::is_power_key(code) {
            return false;
        }
        let held = |t: Option<f32>| t.is_some_and(|t| now - t >= POWER_HOLD_SECS);
        match value {
            1 => {
                self.down_at = Some(now);
                self.fired = false;
                false
            }
            0 => {
                let fire = !self.fired && held(self.down_at);
                self.down_at = None;
                self.fired = false;
                fire
            }
            _ => {
                let fire = !self.fired && held(self.down_at);
                self.fired |= fire;
                fire
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputDevice {
    pub name: String,
    pub event: String,
    keys: Vec<u64>,
}

impl InputDevice {
    pub fn has_key(&self, code: u16) -> bool {
        let (word, bit) = ((code / 64) as usize, code % 64);
        self.keys.get(word).is_some_and(|w| w >> bit & 1 == 1)
    }

    pub fn is_remote_or_keyboard(&self) -> bool {
        [103u16, 108, 105, 106, 28, 352, 353]
            .iter()
            .any(|c| self.has_key(*c))
    }

    pub fn path(&self) -> String {
        self.path_in("/dev/input")
    }

    pub fn path_in(&self, dir: &str) -> String {
        format!("{dir}/{}", self.event)
    }
}

pub fn parse_proc_devices(text: &str) -> Vec<InputDevice> {
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut name = String::new();
        let mut event = None;
        let mut keys = Vec::new();
        for line in block.lines() {
            if let Some(rest) = line.strip_prefix("N: Name=") {
                name = rest.trim().trim_matches('"').to_string();
            } else if let Some(rest) = line.strip_prefix("H: Handlers=") {
                event = rest
                    .split_whitespace()
                    .find(|h| h.starts_with("event"))
                    .map(str::to_string);
            } else if let Some(rest) = line.strip_prefix("B: KEY=") {
                keys = rest
                    .split_whitespace()
                    .rev()
                    .map(|w| u64::from_str_radix(w, 16).unwrap_or(0))
                    .collect();
            }
        }
        if let Some(event) = event {
            out.push(InputDevice { name, event, keys });
        }
    }
    out
}
