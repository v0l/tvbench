use std::collections::VecDeque;

use crate::remote::cec_event;
use glass_bench_core::input::Event;

pub const TV: u8 = 0;
pub const BROADCAST: u8 = 15;
pub const UNREGISTERED: u8 = 15;
pub const PLAYBACK_ADDRESSES: [u8; 3] = [4, 8, 11];
pub const DEVICE_TYPE_PLAYBACK: u8 = 4;
pub const CEC_VERSION_1_4: u8 = 5;
pub const VENDOR_ID: [u8; 3] = [0, 0, 0];
pub const LOG_LINES: usize = 20;
pub const INVALID_PHYS: u16 = 0xffff;

pub mod op {
    pub const FEATURE_ABORT: u8 = 0x00;
    pub const IMAGE_VIEW_ON: u8 = 0x04;
    pub const TEXT_VIEW_ON: u8 = 0x0d;
    pub const STANDBY: u8 = 0x36;
    pub const USER_CONTROL_PRESSED: u8 = 0x44;
    pub const USER_CONTROL_RELEASED: u8 = 0x45;
    pub const GIVE_OSD_NAME: u8 = 0x46;
    pub const SET_OSD_NAME: u8 = 0x47;
    pub const SET_STREAM_PATH: u8 = 0x86;
    pub const REPORT_PHYSICAL_ADDRESS: u8 = 0x84;
    pub const REQUEST_ACTIVE_SOURCE: u8 = 0x85;
    pub const GIVE_PHYSICAL_ADDRESS: u8 = 0x83;
    pub const ACTIVE_SOURCE: u8 = 0x82;
    pub const DEVICE_VENDOR_ID: u8 = 0x87;
    pub const GIVE_POWER_STATUS: u8 = 0x8f;
    pub const REPORT_POWER_STATUS: u8 = 0x90;
    pub const GET_CEC_VERSION: u8 = 0x9f;
    pub const CEC_VERSION: u8 = 0x9e;
    pub const GIVE_VENDOR_ID: u8 = 0x8c;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    On,
    Standby,
    ToOn,
    ToStandby,
}

impl Power {
    pub fn from_byte(b: u8) -> Option<Power> {
        Some(match b {
            0 => Power::On,
            1 => Power::Standby,
            2 => Power::ToOn,
            3 => Power::ToStandby,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Power::On => "on",
            Power::Standby => "standby",
            Power::ToOn => "waking",
            Power::ToStandby => "going to standby",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Msg {
    pub from: u8,
    pub to: u8,
    pub opcode: u8,
    pub params: Vec<u8>,
}

impl Msg {
    pub fn new(from: u8, to: u8, opcode: u8, params: &[u8]) -> Msg {
        Msg {
            from,
            to,
            opcode,
            params: params.to_vec(),
        }
    }

    pub fn describe(&self) -> String {
        let params: Vec<String> = self.params.iter().map(|b| format!("{b:02x}")).collect();
        format!(
            "{:x}->{:x} {} {}",
            self.from,
            self.to,
            opcode_name(self.opcode),
            params.join(" ")
        )
        .trim_end()
        .to_string()
    }
}

pub fn opcode_name(opcode: u8) -> String {
    let name = match opcode {
        op::FEATURE_ABORT => "FEATURE_ABORT",
        op::IMAGE_VIEW_ON => "IMAGE_VIEW_ON",
        op::TEXT_VIEW_ON => "TEXT_VIEW_ON",
        op::STANDBY => "STANDBY",
        op::USER_CONTROL_PRESSED => "USER_CONTROL_PRESSED",
        op::USER_CONTROL_RELEASED => "USER_CONTROL_RELEASED",
        op::GIVE_OSD_NAME => "GIVE_OSD_NAME",
        op::SET_OSD_NAME => "SET_OSD_NAME",
        op::SET_STREAM_PATH => "SET_STREAM_PATH",
        op::REPORT_PHYSICAL_ADDRESS => "REPORT_PHYSICAL_ADDRESS",
        op::REQUEST_ACTIVE_SOURCE => "REQUEST_ACTIVE_SOURCE",
        op::GIVE_PHYSICAL_ADDRESS => "GIVE_PHYSICAL_ADDRESS",
        op::ACTIVE_SOURCE => "ACTIVE_SOURCE",
        op::DEVICE_VENDOR_ID => "DEVICE_VENDOR_ID",
        op::GIVE_POWER_STATUS => "GIVE_DEVICE_POWER_STATUS",
        op::REPORT_POWER_STATUS => "REPORT_POWER_STATUS",
        op::GET_CEC_VERSION => "GET_CEC_VERSION",
        op::CEC_VERSION => "CEC_VERSION",
        op::GIVE_VENDOR_ID => "GIVE_DEVICE_VENDOR_ID",
        other => return format!("OPCODE_{other:02X}"),
    };
    name.to_string()
}

pub fn format_phys(pa: u16) -> String {
    format!(
        "{}.{}.{}.{}",
        pa >> 12,
        (pa >> 8) & 15,
        (pa >> 4) & 15,
        pa & 15
    )
}

pub fn parse_phys(text: &str) -> Option<u16> {
    let parts: Vec<&str> = text.trim().split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut pa = 0u16;
    for p in parts {
        let n = u16::from_str_radix(p.trim(), 16).ok()?;
        if n > 15 {
            return None;
        }
        pa = pa << 4 | n;
    }
    Some(pa)
}

pub fn edid_physical_address(edid: &[u8]) -> Option<u16> {
    if edid.len() < 128 || edid[..8] != [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0] {
        return None;
    }
    let extensions = (edid[126] as usize).min(edid.len() / 128 - 1);
    for n in 1..=extensions {
        let block = &edid[n * 128..(n + 1) * 128];
        if block[0] != 0x02 {
            continue;
        }
        let end = (block[2] as usize).clamp(4, 127);
        let mut i = 4;
        while i < end {
            let tag = block[i] >> 5;
            let len = (block[i] & 0x1f) as usize;
            if i + 1 + len > end {
                break;
            }
            if tag == 3 && len >= 5 && block[i + 1..i + 4] == [0x03, 0x0c, 0x00] {
                return Some(u16::from_be_bytes([block[i + 4], block[i + 5]]));
            }
            i += 1 + len;
        }
    }
    None
}

pub fn allocate_logical_address(mut answers_poll: impl FnMut(u8) -> bool) -> u8 {
    PLAYBACK_ADDRESSES
        .into_iter()
        .find(|la| !answers_poll(*la))
        .unwrap_or(UNREGISTERED)
}

#[derive(Default, Debug, PartialEq)]
pub struct Reaction {
    pub send: Vec<Msg>,
    pub keys: Vec<Event>,
    pub standby: bool,
}

pub struct Playback {
    pub logical: u8,
    pub physical: u16,
    pub osd_name: String,
    pub standby_follows_tv: bool,
    pub tv_power: Option<Power>,
    pub tv_name: Option<String>,
    pub active: bool,
    held: Option<u8>,
    log: VecDeque<String>,
}

impl Playback {
    pub fn new(logical: u8, physical: u16, osd_name: &str) -> Playback {
        Playback {
            logical,
            physical,
            osd_name: osd_name.to_string(),
            standby_follows_tv: false,
            tv_power: None,
            tv_name: None,
            active: false,
            held: None,
            log: VecDeque::new(),
        }
    }

    pub fn log(&self) -> Vec<String> {
        self.log.iter().cloned().collect()
    }

    pub fn note(&mut self, line: String) {
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(line);
    }

    pub fn has_address(&self) -> bool {
        self.logical != UNREGISTERED && self.physical != INVALID_PHYS
    }

    fn to(&self, to: u8, opcode: u8, params: &[u8]) -> Msg {
        Msg::new(self.logical, to, opcode, params)
    }

    fn active_source(&self) -> Msg {
        self.to(BROADCAST, op::ACTIVE_SOURCE, &self.physical.to_be_bytes())
    }

    pub fn make_active(&mut self) -> Vec<Msg> {
        if !self.has_address() {
            return Vec::new();
        }
        self.active = true;
        vec![self.active_source()]
    }

    pub fn wake(&mut self) -> Vec<Msg> {
        if !self.has_address() {
            return Vec::new();
        }
        let mut out = vec![
            self.to(TV, op::IMAGE_VIEW_ON, &[]),
            self.to(TV, op::TEXT_VIEW_ON, &[]),
        ];
        out.extend(self.make_active());
        out
    }

    pub fn set_physical(&mut self, physical: u16) -> Vec<Msg> {
        let appeared = self.physical == INVALID_PHYS && physical != INVALID_PHYS;
        self.physical = physical;
        self.note(format!("physical address {}", format_phys(physical)));
        if appeared { self.wake() } else { Vec::new() }
    }

    pub fn on_message(&mut self, m: &Msg) -> Reaction {
        self.note(m.describe());
        let mut r = Reaction::default();
        let for_us = m.to == self.logical;
        let broadcast = m.to == BROADCAST;
        if !for_us && !broadcast {
            return r;
        }
        match m.opcode {
            op::USER_CONTROL_PRESSED if for_us => {
                if let Some(&code) = m.params.first() {
                    if let Some(prev) = self.held.take() {
                        r.keys.extend(cec_event(prev, false));
                    }
                    if let Some(ev) = cec_event(code, true) {
                        r.keys.push(ev);
                        self.held = Some(code);
                    }
                }
            }
            op::USER_CONTROL_RELEASED if for_us => {
                if let Some(prev) = self.held.take() {
                    r.keys.extend(cec_event(prev, false));
                }
            }
            op::GIVE_POWER_STATUS if for_us => {
                r.send.push(self.to(m.from, op::REPORT_POWER_STATUS, &[0]));
            }
            op::REPORT_POWER_STATUS if m.from == TV => {
                let before = self.tv_power;
                self.tv_power = m.params.first().copied().and_then(Power::from_byte);
                let woke = matches!(before, Some(Power::Standby | Power::ToOn))
                    && self.tv_power == Some(Power::On);
                if woke && self.has_address() {
                    r.send.extend(self.make_active());
                }
            }
            op::STANDBY => {
                if m.from == TV {
                    self.tv_power = Some(Power::Standby);
                    self.active = false;
                    r.standby = self.standby_follows_tv;
                } else if for_us || broadcast {
                    r.standby = self.standby_follows_tv;
                }
            }
            op::GIVE_OSD_NAME if for_us => {
                let name = self.osd_name.as_bytes().to_vec();
                r.send.push(self.to(m.from, op::SET_OSD_NAME, &name));
            }
            op::SET_OSD_NAME if m.from == TV => {
                self.tv_name = Some(String::from_utf8_lossy(&m.params).into_owned());
            }
            op::GIVE_VENDOR_ID if for_us => {
                r.send
                    .push(self.to(BROADCAST, op::DEVICE_VENDOR_ID, &VENDOR_ID));
            }
            op::GET_CEC_VERSION if for_us => {
                r.send
                    .push(self.to(m.from, op::CEC_VERSION, &[CEC_VERSION_1_4]));
            }
            op::GIVE_PHYSICAL_ADDRESS if for_us => {
                let mut p = self.physical.to_be_bytes().to_vec();
                p.push(DEVICE_TYPE_PLAYBACK);
                r.send
                    .push(self.to(BROADCAST, op::REPORT_PHYSICAL_ADDRESS, &p));
            }
            op::REQUEST_ACTIVE_SOURCE if self.active && self.has_address() => {
                r.send.push(self.active_source());
            }
            op::SET_STREAM_PATH
                if self.has_address() && m.params == self.physical.to_be_bytes() =>
            {
                self.active = true;
                r.send.push(self.active_source());
            }
            op::ACTIVE_SOURCE => {
                if m.params != self.physical.to_be_bytes() {
                    self.active = false;
                }
            }
            op::FEATURE_ABORT => {}
            _ if for_us && m.from != BROADCAST => {
                r.send
                    .push(self.to(m.from, op::FEATURE_ABORT, &[m.opcode, 0]));
            }
            _ => {}
        }
        r
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdapterState {
    pub device: String,
    pub physical: Option<u16>,
    pub logical: Option<u8>,
    pub tv_name: Option<String>,
    pub tv_power: Option<String>,
    pub log: Vec<String>,
}

pub fn diag_text(adapters: &[AdapterState]) -> String {
    if adapters.is_empty() {
        return "no CEC adapter found (no /dev/cec*)\n".to_string();
    }
    let mut out = String::new();
    for a in adapters {
        out.push_str(&format!("adapter {}\n", a.device));
        out.push_str(&format!(
            "  physical address: {}\n",
            a.physical.map_or("unknown".into(), format_phys)
        ));
        out.push_str(&format!(
            "  logical address: {}\n",
            a.logical.map_or("none".into(), |l| l.to_string())
        ));
        out.push_str(&format!(
            "  tv name: {}\n",
            a.tv_name.as_deref().unwrap_or("no reply")
        ));
        out.push_str(&format!(
            "  tv power: {}\n",
            a.tv_power.as_deref().unwrap_or("no reply")
        ));
        out.push_str("  last messages:\n");
        let skip = a.log.len().saturating_sub(LOG_LINES);
        for line in &a.log[skip..] {
            out.push_str(&format!("    {line}\n"));
        }
    }
    out
}

pub fn settings_lines(adapters: &[AdapterState]) -> Vec<String> {
    if adapters.is_empty() {
        return vec!["No CEC adapter found".to_string()];
    }
    adapters
        .iter()
        .map(|a| {
            format!(
                "{} {} LA {} {} {}",
                a.device.trim_start_matches("/dev/"),
                a.physical.map_or("no addr".into(), format_phys),
                a.logical.map_or("-".into(), |l| l.to_string()),
                a.tv_name.as_deref().unwrap_or("no reply"),
                a.tv_power.as_deref().unwrap_or("no reply"),
            )
        })
        .collect()
}

pub const STANDBY_CONFIG_FILE: &str = "standby-follows-tv";
pub const STANDBY_BOOT_FILE: &str = "/boot/tvbench-cec-standby";

pub fn standby_follows_tv(config_dir: &std::path::Path, boot_file: &std::path::Path) -> bool {
    match std::fs::read_to_string(config_dir.join(STANDBY_CONFIG_FILE)) {
        Ok(text) => match text.trim() {
            "on" => true,
            "off" => false,
            _ => boot_file.exists(),
        },
        Err(_) => boot_file.exists(),
    }
}

pub fn write_standby_follows_tv(config_dir: &std::path::Path, on: bool) -> std::io::Result<()> {
    let target = config_dir.join(STANDBY_CONFIG_FILE);
    let tmp = config_dir.join(format!("{STANDBY_CONFIG_FILE}.tmp"));
    std::fs::write(&tmp, if on { "on\n" } else { "off\n" })?;
    std::fs::rename(tmp, target)
}
