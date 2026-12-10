use std::collections::HashMap;

pub const PACKET: usize = 188;
pub const PID_PAT: u16 = 0;
pub const PID_NIT: u16 = 0x10;
pub const PID_SDT: u16 = 0x11;
pub const PID_EIT: u16 = 0x12;
pub const PID_TDT: u16 = 0x14;

pub const TABLE_PAT: u8 = 0x00;
pub const TABLE_NIT_ACTUAL: u8 = 0x40;
pub const TABLE_SDT_ACTUAL: u8 = 0x42;
pub const TABLE_SDT_OTHER: u8 = 0x46;
pub const TABLE_EIT_PF_ACTUAL: u8 = 0x4E;
pub const TABLE_TDT: u8 = 0x70;
pub const TABLE_TOT: u8 = 0x73;

const MJD_UNIX_EPOCH: i64 = 40587;
const MAX_SECTION: usize = 4096;

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= (b as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[derive(Default)]
pub struct SectionReader {
    partial: HashMap<u16, Vec<u8>>,
}

impl SectionReader {
    pub fn new() -> SectionReader {
        SectionReader::default()
    }

    pub fn push(&mut self, packet: &[u8]) -> Vec<(u16, Vec<u8>)> {
        let mut out = Vec::new();
        if packet.len() != PACKET || packet[0] != 0x47 || packet[1] & 0x80 != 0 {
            return out;
        }
        let start = packet[1] & 0x40 != 0;
        let pid = (((packet[1] & 0x1F) as u16) << 8) | packet[2] as u16;
        let control = (packet[3] >> 4) & 3;
        if control & 1 == 0 {
            return out;
        }
        let mut at = 4;
        if control & 2 != 0 {
            at += 1 + packet[4] as usize;
        }
        let Some(body) = packet.get(at..) else {
            return out;
        };
        let buf = self.partial.entry(pid).or_default();
        if start {
            let Some((&pointer, rest)) = body.split_first() else {
                return out;
            };
            let pointer = pointer as usize;
            if pointer > rest.len() {
                buf.clear();
                return out;
            }
            buf.extend_from_slice(&rest[..pointer]);
            drain(pid, buf, &mut out);
            buf.clear();
            buf.extend_from_slice(&rest[pointer..]);
        } else if buf.is_empty() {
            return out;
        } else {
            buf.extend_from_slice(body);
        }
        drain(pid, buf, &mut out);
        out
    }
}

fn drain(pid: u16, buf: &mut Vec<u8>, out: &mut Vec<(u16, Vec<u8>)>) {
    loop {
        if buf.len() < 3 || buf[0] == 0xFF {
            if buf.first() == Some(&0xFF) {
                buf.clear();
            }
            return;
        }
        let total = 3 + ((((buf[1] & 0x0F) as usize) << 8) | buf[2] as usize);
        if total > MAX_SECTION {
            buf.clear();
            return;
        }
        if buf.len() < total {
            return;
        }
        let rest = buf.split_off(total);
        let section = std::mem::replace(buf, rest);
        out.push((pid, section));
    }
}

fn checked(section: &[u8]) -> Option<&[u8]> {
    let total = 3 + ((((*section.get(1)? & 0x0F) as usize) << 8) | *section.get(2)? as usize);
    let s = section.get(..total)?;
    if total < 12 || crc32(s) != 0 {
        return None;
    }
    Some(s)
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(((*b.get(i)? as u16) << 8) | *b.get(i + 1)? as u16)
}

fn bcd(b: u8) -> Option<u32> {
    let (h, l) = (b >> 4, b & 15);
    (h < 10 && l < 10).then_some(h as u32 * 10 + l as u32)
}

fn bcd_digits(b: &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for &x in b {
        v = v * 100 + bcd(x)? as u64;
    }
    Some(v)
}

fn descriptors(mut b: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    while b.len() >= 2 {
        let len = b[1] as usize;
        let Some(body) = b.get(2..2 + len) else { break };
        out.push((b[0], body));
        b = &b[2 + len..];
    }
    out
}

pub fn table_id(section: &[u8]) -> Option<u8> {
    section.first().copied()
}

pub fn decode_text(raw: &[u8]) -> String {
    let (charset, body) = match raw.first() {
        Some(0x15) => (Charset::Utf8, &raw[1..]),
        Some(0x10) if raw.len() >= 3 => (Charset::Latin, &raw[3..]),
        Some(b) if *b < 0x20 => (Charset::Latin, &raw[1..]),
        _ => (Charset::Latin, raw),
    };
    let text: String = match charset {
        Charset::Utf8 => String::from_utf8_lossy(body).into_owned(),
        Charset::Latin => body.iter().map(|&b| b as char).collect(),
    };
    text.chars()
        .map(|c| if c == '\u{8a}' { ' ' } else { c })
        .filter(|c| !('\u{80}'..='\u{9f}').contains(c) && (!c.is_control() || c.is_whitespace()))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

enum Charset {
    Utf8,
    Latin,
}

pub fn mjd_bcd_to_unix(mjd: u16, time: &[u8]) -> Option<i64> {
    if mjd == 0xFFFF && time.iter().all(|&b| b == 0xFF) {
        return None;
    }
    let h = bcd(*time.first()?)? as i64;
    let m = bcd(*time.get(1)?)? as i64;
    let s = bcd(*time.get(2)?)? as i64;
    if h > 23 || m > 59 || s > 59 {
        return None;
    }
    Some((mjd as i64 - MJD_UNIX_EPOCH) * 86400 + h * 3600 + m * 60 + s)
}

pub fn duration_bcd(b: &[u8]) -> Option<i64> {
    Some(bcd(*b.first()?)? as i64 * 3600 + bcd(*b.get(1)?)? as i64 * 60 + bcd(*b.get(2)?)? as i64)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pat {
    pub ts_id: u16,
    pub programs: Vec<(u16, u16)>,
    pub nit_pid: Option<u16>,
}

pub fn parse_pat(section: &[u8]) -> Option<Pat> {
    let s = checked(section)?;
    if s[0] != TABLE_PAT {
        return None;
    }
    let mut programs = Vec::new();
    let mut nit_pid = None;
    for e in s.get(8..s.len() - 4)?.as_chunks::<4>().0 {
        let program = u16_at(e, 0)?;
        let pid = u16_at(e, 2)? & 0x1FFF;
        if program == 0 {
            nit_pid = Some(pid);
        } else {
            programs.push((program, pid));
        }
    }
    Some(Pat {
        ts_id: u16_at(s, 3)?,
        programs,
        nit_pid,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceKind {
    Tv,
    Radio,
    Data,
}

pub fn service_kind(service_type: u8) -> ServiceKind {
    match service_type {
        0x01 | 0x11 | 0x16 | 0x17 | 0x19 | 0x1A | 0x1B | 0x1C | 0x1F | 0x20 | 0x21 | 0x22 => {
            ServiceKind::Tv
        }
        0x02 | 0x0A | 0x0B | 0x0C => ServiceKind::Radio,
        _ => ServiceKind::Data,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SdtService {
    pub service_id: u16,
    pub name: String,
    pub provider: String,
    pub service_type: u8,
    pub scrambled: bool,
    pub eit_present_following: bool,
    pub eit_schedule: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sdt {
    pub ts_id: u16,
    pub original_network_id: u16,
    pub actual: bool,
    pub services: Vec<SdtService>,
}

pub fn is_hd(service_type: u8) -> bool {
    matches!(
        service_type,
        0x11 | 0x19 | 0x1A | 0x1B | 0x1C | 0x1F | 0x20 | 0x21 | 0x22
    )
}

pub fn parse_sdt(section: &[u8]) -> Option<Sdt> {
    let s = checked(section)?;
    let actual = match s[0] {
        TABLE_SDT_ACTUAL => true,
        TABLE_SDT_OTHER => false,
        _ => return None,
    };
    let end = s.len() - 4;
    let mut i = 11;
    let mut services = Vec::new();
    while i + 5 <= end {
        let service_id = u16_at(s, i)?;
        let flags = s[i + 2];
        let loop_word = u16_at(s, i + 3)?;
        let len = (loop_word & 0x0FFF) as usize;
        let scrambled = loop_word & 0x1000 != 0;
        let d = s.get(i + 5..(i + 5 + len).min(end))?;
        let mut svc = SdtService {
            service_id,
            name: String::new(),
            provider: String::new(),
            service_type: 0,
            scrambled,
            eit_present_following: flags & 1 != 0,
            eit_schedule: flags & 2 != 0,
        };
        for (tag, body) in descriptors(d) {
            if tag == 0x48 && body.len() >= 3 {
                svc.service_type = body[0];
                let plen = body[1] as usize;
                if let Some(p) = body.get(2..2 + plen) {
                    svc.provider = decode_text(p);
                    if let Some(&nlen) = body.get(2 + plen)
                        && let Some(n) = body.get(3 + plen..3 + plen + nlen as usize)
                    {
                        svc.name = decode_text(n);
                    }
                }
            }
        }
        services.push(svc);
        i += 5 + len;
    }
    Some(Sdt {
        ts_id: u16_at(s, 3)?,
        original_network_id: u16_at(s, 8)?,
        actual,
        services,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Polarisation {
    Horizontal,
    Vertical,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Satellite {
        freq_khz: u32,
        orbital_tenths: u16,
        west: bool,
        pol: Polarisation,
        dvbs2: bool,
        symbol_rate: u32,
    },
    Cable {
        freq_khz: u32,
        symbol_rate: u32,
        modulation: u8,
    },
    Terrestrial {
        freq_khz: u32,
        bandwidth_khz: u32,
        dvbt2: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NitTransport {
    pub ts_id: u16,
    pub original_network_id: u16,
    pub delivery: Option<Delivery>,
    pub lcn: Vec<(u16, u16)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nit {
    pub network_id: u16,
    pub name: String,
    pub transports: Vec<NitTransport>,
}

fn delivery_of(tag: u8, b: &[u8]) -> Option<Delivery> {
    match tag {
        0x43 if b.len() >= 11 => {
            let freq = bcd_digits(&b[0..4])?;
            let orbital = bcd_digits(&b[4..6])? as u16;
            let pol = match (b[6] >> 5) & 3 {
                0 => Polarisation::Horizontal,
                1 => Polarisation::Vertical,
                2 => Polarisation::Left,
                _ => Polarisation::Right,
            };
            let rate = bcd_digits(&[b[7], b[8], b[9], b[10] & 0xF0])? / 10;
            Some(Delivery::Satellite {
                freq_khz: (freq * 10) as u32,
                orbital_tenths: orbital,
                west: b[6] & 0x80 == 0,
                pol,
                dvbs2: b[6] & 0x04 != 0,
                symbol_rate: (rate / 10) as u32,
            })
        }
        0x44 if b.len() >= 11 => {
            let freq = bcd_digits(&b[0..4])?;
            let rate = bcd_digits(&[b[7], b[8], b[9], b[10] & 0xF0])? / 10;
            Some(Delivery::Cable {
                freq_khz: (freq / 10) as u32,
                symbol_rate: (rate / 10) as u32,
                modulation: b[6],
            })
        }
        0x5A if b.len() >= 5 => {
            let f = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
            let bandwidth = match b[4] >> 5 {
                0 => 8000,
                1 => 7000,
                2 => 6000,
                _ => 5000,
            };
            Some(Delivery::Terrestrial {
                freq_khz: f / 100,
                bandwidth_khz: bandwidth,
                dvbt2: false,
            })
        }
        0x7F if b.first() == Some(&0x04) && b.len() >= 7 => {
            let f = u32::from_be_bytes([b[3], b[4], b[5], b[6]]);
            Some(Delivery::Terrestrial {
                freq_khz: f / 100,
                bandwidth_khz: 8000,
                dvbt2: true,
            })
        }
        _ => None,
    }
}

pub fn parse_nit(section: &[u8]) -> Option<Nit> {
    let s = checked(section)?;
    if s[0] != TABLE_NIT_ACTUAL && s[0] != 0x41 {
        return None;
    }
    let end = s.len() - 4;
    let net_len = (u16_at(s, 8)? & 0x0FFF) as usize;
    let net_d = s.get(10..10 + net_len)?;
    let mut name = String::new();
    for (tag, body) in descriptors(net_d) {
        if tag == 0x40 {
            name = decode_text(body);
        }
    }
    let mut i = 10 + net_len;
    let loop_len = (u16_at(s, i)? & 0x0FFF) as usize;
    i += 2;
    let stop = (i + loop_len).min(end);
    let mut transports = Vec::new();
    while i + 6 <= stop {
        let ts_id = u16_at(s, i)?;
        let onid = u16_at(s, i + 2)?;
        let len = (u16_at(s, i + 4)? & 0x0FFF) as usize;
        let d = s.get(i + 6..(i + 6 + len).min(stop))?;
        let mut t = NitTransport {
            ts_id,
            original_network_id: onid,
            delivery: None,
            lcn: Vec::new(),
        };
        for (tag, body) in descriptors(d) {
            if let Some(x) = delivery_of(tag, body) {
                t.delivery = Some(x);
            } else if tag == 0x83 {
                for e in body.as_chunks::<4>().0 {
                    if let Some(sid) = u16_at(e, 0)
                        && e[2] & 0x80 != 0
                    {
                        t.lcn.push((sid, u16_at(e, 2).unwrap_or(0) & 0x03FF));
                    }
                }
            }
        }
        transports.push(t);
        i += 6 + len;
    }
    Some(Nit {
        network_id: u16_at(s, 3)?,
        name,
        transports,
    })
}

pub const TABLE_BAT: u8 = 0x4A;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatTransport {
    pub ts_id: u16,
    pub original_network_id: u16,
    pub services: Vec<(u16, u8)>,
    pub lcn: Vec<(u16, u16)>,
    pub numbers: Vec<(u16, u16, u16)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bat {
    pub bouquet_id: u16,
    pub name: String,
    pub transports: Vec<BatTransport>,
}

pub fn parse_bat(section: &[u8]) -> Option<Bat> {
    let s = checked(section)?;
    if s[0] != TABLE_BAT {
        return None;
    }
    let end = s.len() - 4;
    let top_len = (u16_at(s, 8)? & 0x0FFF) as usize;
    let top = s.get(10..10 + top_len)?;
    let mut name = String::new();
    for (tag, body) in descriptors(top) {
        if tag == 0x47 {
            name = decode_text(body);
        }
    }
    let mut i = 10 + top_len;
    let loop_len = (u16_at(s, i)? & 0x0FFF) as usize;
    i += 2;
    let stop = (i + loop_len).min(end);
    let mut transports = Vec::new();
    while i + 6 <= stop {
        let len = (u16_at(s, i + 4)? & 0x0FFF) as usize;
        let d = s.get(i + 6..(i + 6 + len).min(stop))?;
        let mut t = BatTransport {
            ts_id: u16_at(s, i)?,
            original_network_id: u16_at(s, i + 2)?,
            ..BatTransport::default()
        };
        for (tag, body) in descriptors(d) {
            match tag {
                0x41 => {
                    for e in body.as_chunks::<3>().0 {
                        t.services.push((u16::from_be_bytes([e[0], e[1]]), e[2]));
                    }
                }
                0x83 => {
                    for e in body.as_chunks::<4>().0 {
                        if e[2] & 0x80 != 0 {
                            let n = u16::from_be_bytes([e[2], e[3]]) & 0x03FF;
                            t.lcn.push((u16::from_be_bytes([e[0], e[1]]), n));
                        }
                    }
                }
                0xB1 if body.len() >= 2 => {
                    let region = u16::from_be_bytes([body[0], body[1]]);
                    for e in body[2..].as_chunks::<9>().0 {
                        let sid = u16::from_be_bytes([e[0], e[1]]);
                        if !t.services.iter().any(|(s, _)| *s == sid) {
                            t.services.push((sid, e[2]));
                        }
                        let number = u16::from_be_bytes([e[5], e[6]]);
                        if number != 0 && number != 0xFFFF {
                            t.numbers
                                .push((u16::from_be_bytes([e[0], e[1]]), region, number));
                        }
                    }
                }
                _ => {}
            }
        }
        transports.push(t);
        i += 6 + len;
    }
    Some(Bat {
        bouquet_id: u16_at(s, 3)?,
        name,
        transports,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortEvent {
    pub language: String,
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EitEvent {
    pub event_id: u16,
    pub start: i64,
    pub duration: i64,
    pub scrambled: bool,
    pub texts: Vec<ShortEvent>,
    pub extended: Vec<(String, String)>,
    pub content: Option<u8>,
    pub min_age: Option<u8>,
    pub crid_series: Option<String>,
    pub crid_episode: Option<String>,
}

impl EitEvent {
    pub fn extended_for(&self, languages: &[&str]) -> Option<&str> {
        languages
            .iter()
            .find_map(|l| {
                self.extended
                    .iter()
                    .find(|(lang, _)| lang.eq_ignore_ascii_case(l))
            })
            .or_else(|| self.extended.first())
            .map(|(_, t)| t.as_str())
    }

    pub fn text_for(&self, languages: &[&str]) -> Option<&ShortEvent> {
        languages
            .iter()
            .find_map(|l| {
                self.texts
                    .iter()
                    .find(|t| t.language.eq_ignore_ascii_case(l))
            })
            .or_else(|| self.texts.first())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Eit {
    pub service_id: u16,
    pub ts_id: u16,
    pub original_network_id: u16,
    pub table_id: u8,
    pub events: Vec<EitEvent>,
}

impl Eit {
    pub fn present_following(&self) -> bool {
        self.table_id == 0x4E || self.table_id == 0x4F
    }
}

fn short_event(b: &[u8]) -> Option<ShortEvent> {
    let language = String::from_utf8_lossy(b.get(0..3)?).to_string();
    let nlen = *b.get(3)? as usize;
    let name = decode_text(b.get(4..4 + nlen)?);
    let tlen = *b.get(4 + nlen)? as usize;
    let text = decode_text(b.get(5 + nlen..5 + nlen + tlen)?);
    Some(ShortEvent {
        language,
        name,
        text,
    })
}

fn extended_events(d: &[u8]) -> Vec<(String, String)> {
    let mut parts: Vec<(u8, String, String)> = Vec::new();
    for (tag, body) in descriptors(d) {
        if tag != 0x4E || body.len() < 6 {
            continue;
        }
        let number = body[0] >> 4;
        let language = String::from_utf8_lossy(&body[1..4]).to_string();
        let items_len = body[4] as usize;
        let Some(&text_len) = body.get(5 + items_len) else {
            continue;
        };
        let Some(raw) = body.get(6 + items_len..6 + items_len + text_len as usize) else {
            continue;
        };
        parts.push((number, language, decode_text(raw)));
    }
    parts.sort_by_key(|p| p.0);
    let mut out: Vec<(String, String)> = Vec::new();
    for (_, lang, text) in parts {
        match out.iter_mut().find(|(l, _)| *l == lang) {
            Some((_, t)) => {
                if !t.is_empty() && !text.is_empty() {
                    t.push(' ');
                }
                t.push_str(&text);
            }
            None => out.push((lang, text)),
        }
    }
    out
}

fn content_nibble(d: &[u8]) -> Option<u8> {
    descriptors(d)
        .into_iter()
        .filter(|(tag, _)| *tag == 0x54)
        .find_map(|(_, body)| body.first().map(|b| b >> 4))
        .filter(|n| *n != 0)
}

fn min_age(d: &[u8]) -> Option<u8> {
    descriptors(d)
        .into_iter()
        .filter(|(tag, _)| *tag == 0x55)
        .find_map(|(_, body)| body.get(3).copied())
        .filter(|r| (1..=0x0F).contains(r))
        .map(|r| r + 3)
}

fn crids(d: &[u8]) -> (Option<String>, Option<String>) {
    let (mut series, mut episode) = (None, None);
    for (tag, body) in descriptors(d) {
        if tag != 0x76 {
            continue;
        }
        let mut b = body;
        while let Some(&head) = b.first() {
            let (kind, location) = (head >> 2, head & 3);
            let (value, used) = match location {
                0 => {
                    let Some(&n) = b.get(1) else { break };
                    let Some(raw) = b.get(2..2 + n as usize) else {
                        break;
                    };
                    (Some(decode_text(raw)), 2 + n as usize)
                }
                1 => (None, 3),
                _ => (None, 1),
            };
            if let Some(v) = value.filter(|v| !v.is_empty()) {
                match kind {
                    0x01 | 0x31 => episode = episode.or(Some(v)),
                    0x02 | 0x32 => series = series.or(Some(v)),
                    _ => {}
                }
            }
            b = b.get(used..).unwrap_or(&[]);
        }
    }
    (series, episode)
}

pub fn genre_label(nibble: u8) -> &'static str {
    match nibble {
        1 => "Movie",
        2 => "News",
        3 => "Entertainment",
        4 => "Sport",
        5 => "Children",
        6 => "Music",
        7 => "Arts",
        8 => "Society",
        9 => "Education",
        10 => "Leisure",
        _ => "",
    }
}

pub fn parse_eit(section: &[u8]) -> Option<Eit> {
    let s = checked(section)?;
    let t = s[0];
    if t != 0x4E && t != 0x4F && !(0x50..=0x6F).contains(&t) {
        return None;
    }
    let end = s.len() - 4;
    let mut i = 14;
    let mut events = Vec::new();
    while i + 12 <= end {
        let event_id = u16_at(s, i)?;
        let start = mjd_bcd_to_unix(u16_at(s, i + 2)?, s.get(i + 4..i + 7)?);
        let duration = duration_bcd(s.get(i + 7..i + 10)?);
        let word = u16_at(s, i + 10)?;
        let len = (word & 0x0FFF) as usize;
        let d = s.get(i + 12..(i + 12 + len).min(end))?;
        i += 12 + len;
        let (Some(start), Some(duration)) = (start, duration) else {
            continue;
        };
        let texts: Vec<ShortEvent> = descriptors(d)
            .into_iter()
            .filter(|(tag, _)| *tag == 0x4D)
            .filter_map(|(_, body)| short_event(body))
            .collect();
        let (crid_series, crid_episode) = crids(d);
        events.push(EitEvent {
            event_id,
            start,
            duration,
            scrambled: word & 0x1000 != 0,
            texts,
            extended: extended_events(d),
            content: content_nibble(d),
            min_age: min_age(d),
            crid_series,
            crid_episode,
        });
    }
    Some(Eit {
        service_id: u16_at(s, 3)?,
        ts_id: u16_at(s, 8)?,
        original_network_id: u16_at(s, 10)?,
        table_id: t,
        events,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EsKind {
    Video,
    Audio,
    Subtitle,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EsStream {
    pub pid: u16,
    pub stream_type: u8,
    pub kind: EsKind,
    pub language: String,
    pub scrambled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pmt {
    pub program: u16,
    pub pcr_pid: u16,
    pub scrambled: bool,
    pub streams: Vec<EsStream>,
}

pub fn parse_pmt(section: &[u8]) -> Option<Pmt> {
    let s = checked(section)?;
    if s[0] != 0x02 {
        return None;
    }
    let end = s.len() - 4;
    let pcr_pid = u16_at(s, 8)? & 0x1FFF;
    let info_len = (u16_at(s, 10)? & 0x0FFF) as usize;
    let program_ca = descriptors(s.get(12..12 + info_len)?)
        .iter()
        .any(|(t, _)| *t == 0x09);
    let mut i = 12 + info_len;
    let mut streams = Vec::new();
    while i + 5 <= end {
        let stream_type = s[i];
        let pid = u16_at(s, i + 1)? & 0x1FFF;
        let len = (u16_at(s, i + 3)? & 0x0FFF) as usize;
        let d = descriptors(s.get(i + 5..(i + 5 + len).min(end))?);
        i += 5 + len;
        let mut kind = match stream_type {
            0x01 | 0x02 | 0x10 | 0x1B | 0x24 | 0x42 => EsKind::Video,
            0x03 | 0x04 | 0x0F | 0x11 | 0x81 | 0x87 => EsKind::Audio,
            _ => EsKind::Other,
        };
        let mut language = String::new();
        let mut scrambled = false;
        for (tag, body) in d {
            match tag {
                0x09 => scrambled = true,
                0x0A if body.len() >= 3 => {
                    language = String::from_utf8_lossy(&body[..3]).to_string();
                }
                0x59 => kind = EsKind::Subtitle,
                0x6A | 0x7A | 0x7C | 0x7F | 0x81 if kind == EsKind::Other => kind = EsKind::Audio,
                0x56 if kind == EsKind::Other => kind = EsKind::Subtitle,
                _ => {}
            }
        }
        streams.push(EsStream {
            pid,
            stream_type,
            kind,
            language,
            scrambled,
        });
    }
    Some(Pmt {
        program: u16_at(s, 3)?,
        pcr_pid,
        scrambled: program_ca,
        streams,
    })
}

pub fn parse_tdt(section: &[u8]) -> Option<i64> {
    if section.len() < 8 || section[0] != TABLE_TDT {
        return None;
    }
    mjd_bcd_to_unix(u16_at(section, 3)?, section.get(5..8)?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tot {
    pub utc: i64,
    pub offset_minutes: Option<i32>,
}

pub fn parse_tot(section: &[u8]) -> Option<Tot> {
    let s = checked(section)?;
    if s[0] != TABLE_TOT {
        return None;
    }
    let utc = mjd_bcd_to_unix(u16_at(s, 3)?, s.get(5..8)?)?;
    let len = (u16_at(s, 8)? & 0x0FFF) as usize;
    let d = s.get(10..(10 + len).min(s.len() - 4))?;
    let mut offset_minutes = None;
    for (tag, body) in descriptors(d) {
        if tag == 0x58 && body.len() >= 13 {
            let sign = if body[3] & 1 != 0 { -1 } else { 1 };
            if let (Some(h), Some(m)) = (bcd(body[4]), bcd(body[5])) {
                offset_minutes = Some(sign * (h as i32 * 60 + m as i32));
            }
        }
    }
    Some(Tot {
        utc,
        offset_minutes,
    })
}

pub mod build {
    use super::*;

    pub fn section(table: u8, id: u16, body: &[u8]) -> Vec<u8> {
        let total = 3 + 5 + body.len() + 4;
        let len = total - 3;
        let mut s = vec![
            table,
            0xB0 | ((len >> 8) as u8 & 0x0F),
            len as u8,
            (id >> 8) as u8,
            id as u8,
            0xC1,
            0,
            0,
        ];
        s.extend_from_slice(body);
        let crc = crc32(&s);
        s.extend_from_slice(&crc.to_be_bytes());
        s
    }

    pub fn numbered(section: &[u8], number: u8, last: u8) -> Vec<u8> {
        let mut s = section[..section.len() - 4].to_vec();
        s[6] = number;
        s[7] = last;
        let crc = crc32(&s);
        s.extend_from_slice(&crc.to_be_bytes());
        s
    }

    pub fn packets(pid: u16, section: &[u8], counter: &mut u8) -> Vec<u8> {
        let mut out = Vec::new();
        let mut first = true;
        let mut data: Vec<u8> = Vec::new();
        data.push(0);
        data.extend_from_slice(section);
        let mut rest = &data[..];
        while !rest.is_empty() {
            let take = rest.len().min(184);
            let mut p = vec![
                0x47,
                ((pid >> 8) as u8 & 0x1F) | if first { 0x40 } else { 0 },
            ];
            p.push(pid as u8);
            p.push(0x10 | (*counter & 0x0F));
            *counter = (*counter + 1) & 0x0F;
            p.extend_from_slice(&rest[..take]);
            p.resize(PACKET, 0xFF);
            out.extend_from_slice(&p);
            rest = &rest[take..];
            first = false;
        }
        out
    }

    pub fn pmt(program: u16, pcr: u16, streams: &[(u8, u16, Vec<u8>)], ca: bool) -> Vec<u8> {
        let info: Vec<u8> = if ca {
            vec![0x09, 4, 0x06, 0x04, 0xE0, 0x10]
        } else {
            vec![]
        };
        let mut body = vec![0xE0 | (pcr >> 8) as u8, pcr as u8];
        body.extend_from_slice(&[0xF0 | (info.len() >> 8) as u8, info.len() as u8]);
        body.extend_from_slice(&info);
        for (t, pid, d) in streams {
            body.extend_from_slice(&[*t, 0xE0 | (pid >> 8) as u8, *pid as u8]);
            body.extend_from_slice(&[0xF0 | (d.len() >> 8) as u8, d.len() as u8]);
            body.extend_from_slice(d);
        }
        section(0x02, program, &body)
    }

    pub fn pat(ts_id: u16, nit_pid: u16, programs: &[(u16, u16)]) -> Vec<u8> {
        let mut body = vec![0, 0, 0xE0 | (nit_pid >> 8) as u8, nit_pid as u8];
        for (p, pid) in programs {
            body.extend_from_slice(&[
                (p >> 8) as u8,
                *p as u8,
                0xE0 | (pid >> 8) as u8,
                *pid as u8,
            ]);
        }
        section(TABLE_PAT, ts_id, &body)
    }

    pub fn service_descriptor(service_type: u8, provider: &str, name: &str) -> Vec<u8> {
        let mut d = vec![0x48, (3 + provider.len() + name.len()) as u8, service_type];
        d.push(provider.len() as u8);
        d.extend_from_slice(provider.as_bytes());
        d.push(name.len() as u8);
        d.extend_from_slice(name.as_bytes());
        d
    }

    pub fn sdt(ts_id: u16, onid: u16, services: &[(u16, bool, Vec<u8>)]) -> Vec<u8> {
        let mut body = vec![(onid >> 8) as u8, onid as u8, 0xFF];
        for (sid, scrambled, d) in services {
            body.extend_from_slice(&[(sid >> 8) as u8, *sid as u8, 0xFD]);
            let word = 0x8000 | if *scrambled { 0x1000 } else { 0 } | d.len() as u16;
            body.extend_from_slice(&[(word >> 8) as u8, word as u8]);
            body.extend_from_slice(d);
        }
        section(TABLE_SDT_ACTUAL, ts_id, &body)
    }

    pub fn bcd_byte(v: u32) -> u8 {
        (((v / 10) << 4) | (v % 10)) as u8
    }

    pub fn satellite_descriptor(
        freq_khz: u32,
        orbital_tenths: u16,
        pol_bits: u8,
        dvbs2: bool,
        symbol_rate: u32,
    ) -> Vec<u8> {
        let f = freq_khz / 10;
        let o = orbital_tenths as u32;
        let r = symbol_rate * 10;
        let mut d = vec![0x43, 11];
        for div in [1_000_000, 10_000, 100] {
            d.push(bcd_byte(f / div % 100));
        }
        d.push(bcd_byte(f % 100));
        d.push(bcd_byte(o / 100 % 100));
        d.push(bcd_byte(o % 100));
        d.push(0x80 | (pol_bits << 5) | if dvbs2 { 4 } else { 0 } | 1);
        d.push(bcd_byte(r / 100_000 % 100));
        d.push(bcd_byte(r / 1_000 % 100));
        d.push(bcd_byte(r / 10 % 100));
        d.push(((r % 10) as u8) << 4);
        d
    }

    pub fn terrestrial_descriptor(freq_khz: u32) -> Vec<u8> {
        let f = (freq_khz * 100).to_be_bytes();
        let mut d = vec![0x5A, 11, f[0], f[1], f[2], f[3], 0x00];
        d.extend_from_slice(&[0; 6]);
        d
    }

    pub fn lcn_descriptor(entries: &[(u16, u16)]) -> Vec<u8> {
        let mut d = vec![0x83, (entries.len() * 4) as u8];
        for (sid, lcn) in entries {
            let w = 0xFC00 | lcn;
            d.extend_from_slice(&[(sid >> 8) as u8, *sid as u8, (w >> 8) as u8, w as u8]);
        }
        d
    }

    pub fn nit(network_id: u16, name: &str, transports: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut nd = vec![0x40, name.len() as u8];
        nd.extend_from_slice(name.as_bytes());
        let mut body = vec![0xF0 | (nd.len() >> 8) as u8, nd.len() as u8];
        body.extend_from_slice(&nd);
        let mut ts = Vec::new();
        for (tsid, onid, d) in transports {
            ts.extend_from_slice(&[
                (tsid >> 8) as u8,
                *tsid as u8,
                (onid >> 8) as u8,
                *onid as u8,
            ]);
            ts.extend_from_slice(&[0xF0 | (d.len() >> 8) as u8, d.len() as u8]);
            ts.extend_from_slice(d);
        }
        body.extend_from_slice(&[0xF0 | (ts.len() >> 8) as u8, ts.len() as u8]);
        body.extend_from_slice(&ts);
        section(TABLE_NIT_ACTUAL, network_id, &body)
    }

    pub fn unix_to_mjd_bcd(t: i64) -> [u8; 5] {
        let days = t.div_euclid(86400);
        let secs = t.rem_euclid(86400) as u32;
        let mjd = (days + MJD_UNIX_EPOCH) as u16;
        [
            (mjd >> 8) as u8,
            mjd as u8,
            bcd_byte(secs / 3600),
            bcd_byte(secs / 60 % 60),
            bcd_byte(secs % 60),
        ]
    }

    pub fn short_event_descriptor(lang: &str, name: &[u8], text: &[u8]) -> Vec<u8> {
        let mut d = vec![0x4D, (5 + name.len() + text.len()) as u8];
        d.extend_from_slice(lang.as_bytes());
        d.push(name.len() as u8);
        d.extend_from_slice(name);
        d.push(text.len() as u8);
        d.extend_from_slice(text);
        d
    }

    pub fn extended_event_descriptor(number: u8, last: u8, lang: &str, text: &[u8]) -> Vec<u8> {
        let mut d = vec![0x4E, (6 + text.len()) as u8, (number << 4) | last];
        d.extend_from_slice(lang.as_bytes());
        d.push(0);
        d.push(text.len() as u8);
        d.extend_from_slice(text);
        d
    }

    pub fn content_descriptor(nibble: u8) -> Vec<u8> {
        vec![0x54, 2, nibble << 4, 0]
    }

    pub fn crid_descriptor(entries: &[(u8, &str)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (kind, crid) in entries {
            body.push(kind << 2);
            body.push(crid.len() as u8);
            body.extend_from_slice(crid.as_bytes());
        }
        let mut d = vec![0x76, body.len() as u8];
        d.extend(body);
        d
    }

    pub fn rating_descriptor(country: &str, rating: u8) -> Vec<u8> {
        let mut d = vec![0x55, 4];
        d.extend_from_slice(country.as_bytes());
        d.push(rating);
        d
    }

    pub fn bat(
        bouquet_id: u16,
        name: &str,
        transports: &[(u16, u16, Vec<u8>)],
    ) -> Vec<u8> {
        let mut nd = vec![0x47, name.len() as u8];
        nd.extend_from_slice(name.as_bytes());
        let mut body = vec![0xF0 | (nd.len() >> 8) as u8, nd.len() as u8];
        body.extend_from_slice(&nd);
        let mut ts = Vec::new();
        for (tsid, onid, d) in transports {
            ts.extend_from_slice(&[
                (tsid >> 8) as u8,
                *tsid as u8,
                (onid >> 8) as u8,
                *onid as u8,
            ]);
            ts.extend_from_slice(&[0xF0 | (d.len() >> 8) as u8, d.len() as u8]);
            ts.extend_from_slice(d);
        }
        body.extend_from_slice(&[0xF0 | (ts.len() >> 8) as u8, ts.len() as u8]);
        body.extend_from_slice(&ts);
        section(TABLE_BAT, bouquet_id, &body)
    }

    pub fn service_list_descriptor(services: &[(u16, u8)]) -> Vec<u8> {
        let mut d = vec![0x41, (services.len() * 3) as u8];
        for (sid, t) in services {
            d.extend_from_slice(&[(sid >> 8) as u8, *sid as u8, *t]);
        }
        d
    }

    pub fn sky_numbers_descriptor(region: u16, entries: &[(u16, u8, u16)]) -> Vec<u8> {
        let mut d = vec![0xB1, (2 + entries.len() * 9) as u8, (region >> 8) as u8, region as u8];
        for (sid, t, number) in entries {
            d.extend_from_slice(&[(sid >> 8) as u8, *sid as u8, *t, 0x0B, 0xBC]);
            d.extend_from_slice(&[(number >> 8) as u8, *number as u8, 0x3B, 0xBF]);
        }
        d
    }

    pub fn event(event_id: u16, start: i64, duration: i64, descriptors: &[u8]) -> Vec<u8> {
        let mut e = vec![(event_id >> 8) as u8, event_id as u8];
        e.extend_from_slice(&unix_to_mjd_bcd(start));
        let d = duration as u32;
        e.extend_from_slice(&[bcd_byte(d / 3600), bcd_byte(d / 60 % 60), bcd_byte(d % 60)]);
        let w = 0x8000 | descriptors.len() as u16;
        e.extend_from_slice(&[(w >> 8) as u8, w as u8]);
        e.extend_from_slice(descriptors);
        e
    }

    pub fn eit(table: u8, service_id: u16, ts_id: u16, onid: u16, events: &[Vec<u8>]) -> Vec<u8> {
        let mut body = vec![
            (ts_id >> 8) as u8,
            ts_id as u8,
            (onid >> 8) as u8,
            onid as u8,
            0,
            table,
        ];
        for e in events {
            body.extend_from_slice(e);
        }
        section(table, service_id, &body)
    }

    pub fn tdt(t: i64) -> Vec<u8> {
        let mut s = vec![TABLE_TDT, 0x70, 5];
        s.extend_from_slice(&unix_to_mjd_bcd(t));
        s
    }

    pub fn tot(t: i64, offset_minutes: i32) -> Vec<u8> {
        let mut d = vec![
            0x58,
            13,
            b'i',
            b'r',
            b'l',
            0x02 | (offset_minutes < 0) as u8,
        ];
        let m = offset_minutes.unsigned_abs();
        d.extend_from_slice(&[bcd_byte(m / 60), bcd_byte(m % 60)]);
        d.extend_from_slice(&[0xFF; 7]);
        let mut s = vec![TABLE_TOT, 0xF0, 0];
        s.extend_from_slice(&unix_to_mjd_bcd(t));
        s.extend_from_slice(&[0xF0 | (d.len() >> 8) as u8, d.len() as u8]);
        s.extend_from_slice(&d);
        let len = s.len() + 4 - 3;
        s[1] = 0xF0 | (len >> 8) as u8;
        s[2] = len as u8;
        let crc = crc32(&s);
        s.extend_from_slice(&crc.to_be_bytes());
        s
    }
}

#[cfg(test)]
mod tests {
    use super::build::*;
    use super::*;

    const T0: i64 = 1_800_000_000;

    fn read_all(pid: u16, section: &[u8]) -> Vec<Vec<u8>> {
        let mut c = 0;
        let mut r = SectionReader::new();
        packets(pid, section, &mut c)
            .chunks(PACKET)
            .flat_map(|p| r.push(p))
            .map(|(_, s)| s)
            .collect()
    }

    #[test]
    fn crc_of_a_whole_section_is_zero() {
        assert_eq!(crc32(&pat(1, 16, &[(100, 256)])), 0);
    }

    #[test]
    fn pat_lists_programs_and_the_nit_pid() {
        let s = pat(7, 16, &[(100, 256), (101, 300)]);
        let got = parse_pat(&s).unwrap();
        assert_eq!(got.ts_id, 7);
        assert_eq!(got.nit_pid, Some(16));
        assert_eq!(got.programs, vec![(100, 256), (101, 300)]);
    }

    #[test]
    fn pmt_lists_streams_with_kind_language_and_ca() {
        let s = pmt(
            100,
            256,
            &[
                (0x1B, 256, vec![]),
                (0x04, 257, vec![0x0A, 4, b'e', b'n', b'g', 0]),
                (0x06, 258, vec![0x59, 8, b'e', b'n', b'g', 0x10, 0, 1, 0, 1]),
            ],
            false,
        );
        let p = parse_pmt(&s).unwrap();
        assert_eq!(p.pcr_pid, 256);
        assert!(!p.scrambled);
        assert_eq!(p.streams[0].kind, EsKind::Video);
        assert_eq!(p.streams[1].kind, EsKind::Audio);
        assert_eq!(p.streams[1].language, "eng");
        assert_eq!(p.streams[2].kind, EsKind::Subtitle);
        assert!(
            parse_pmt(&pmt(100, 256, &[(0x1B, 256, vec![])], true))
                .unwrap()
                .scrambled
        );
    }

    #[test]
    fn sdt_carries_names_kinds_and_the_scrambled_flag() {
        let s = sdt(
            7,
            2,
            &[
                (100, false, service_descriptor(0x19, "BBC", "BBC One HD")),
                (101, true, service_descriptor(0x02, "BBC", "Radio 4")),
            ],
        );
        let got = parse_sdt(&s).unwrap();
        assert_eq!(got.original_network_id, 2);
        assert_eq!(got.services[0].name, "BBC One HD");
        assert!(!got.services[0].scrambled);
        assert_eq!(service_kind(got.services[0].service_type), ServiceKind::Tv);
        assert!(got.services[1].scrambled);
        assert_eq!(
            service_kind(got.services[1].service_type),
            ServiceKind::Radio
        );
    }

    #[test]
    fn nit_carries_satellite_delivery_and_lcn() {
        let mut d = satellite_descriptor(10_847_000, 282, 0, true, 22_000);
        d.extend(lcn_descriptor(&[(100, 101)]));
        let s = nit(0x3001, "Astra", &[(7, 2, d)]);
        let got = parse_nit(&s).unwrap();
        assert_eq!(got.name, "Astra");
        let t = &got.transports[0];
        assert_eq!(t.lcn, vec![(100, 101)]);
        match t.delivery.unwrap() {
            Delivery::Satellite {
                freq_khz,
                orbital_tenths,
                pol,
                dvbs2,
                symbol_rate,
                ..
            } => {
                assert_eq!(freq_khz, 10_847_000);
                assert_eq!(orbital_tenths, 282);
                assert_eq!(pol, Polarisation::Horizontal);
                assert!(dvbs2);
                assert_eq!(symbol_rate, 22_000);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn bat_carries_the_bouquet_name_service_lists_and_numbers() {
        let mut d = service_list_descriptor(&[(100, 0x19), (101, 0x02)]);
        d.extend(lcn_descriptor(&[(100, 101)]));
        d.extend(sky_numbers_descriptor(1, &[(101, 2, 951)]));
        let s = bat(0x1004, "Sky Bouquet 4", &[(7, 2, d)]);
        let got = parse_bat(&s).unwrap();
        assert_eq!(got.bouquet_id, 0x1004);
        assert_eq!(got.name, "Sky Bouquet 4");
        let t = &got.transports[0];
        assert_eq!((t.ts_id, t.original_network_id), (7, 2));
        assert_eq!(t.services, vec![(100, 0x19), (101, 0x02)]);
        assert_eq!(t.lcn, vec![(100, 101)]);
        assert_eq!(t.numbers, vec![(101, 1, 951)]);
        assert_eq!(parse_nit(&s), None);
        assert_eq!(parse_bat(&nit(1, "x", &[])), None);
    }

    #[test]
    fn sdt_names_the_provider_and_flags_hd_by_service_type() {
        let s = sdt(
            7,
            2,
            &[
                (100, false, service_descriptor(0x19, "BSkyB", "BBC One HD")),
                (101, false, service_descriptor(0x01, "BSkyB", "ITV")),
            ],
        );
        let got = parse_sdt(&s).unwrap();
        assert_eq!(got.services[0].provider, "BSkyB");
        assert!(is_hd(got.services[0].service_type));
        assert!(!is_hd(got.services[1].service_type));
    }

    #[test]
    fn eit_carries_series_and_episode_crids_and_the_rating() {
        let mut d = short_event_descriptor("eng", b"Show", b"Short");
        d.extend(crid_descriptor(&[
            (1, "/EP123"),
            (2, "/SERIES9"),
        ]));
        d.extend(rating_descriptor("GBR", 0x0A));
        d.extend(content_descriptor(1));
        let s = eit(0x50, 100, 7, 2, &[event(1, T0, 1800, &d)]);
        let e = &parse_eit(&s).unwrap().events[0];
        assert_eq!(e.crid_episode.as_deref(), Some("/EP123"));
        assert_eq!(e.crid_series.as_deref(), Some("/SERIES9"));
        assert_eq!(e.min_age, Some(13));
        assert_eq!(e.content, Some(1));
        let plain = eit(0x50, 100, 7, 2, &[event(1, T0, 1800, &short_event_descriptor("eng", b"A", b""))]);
        let e = &parse_eit(&plain).unwrap().events[0];
        assert_eq!((e.crid_series.clone(), e.crid_episode.clone()), (None, None));
    }

    #[test]
    fn nit_carries_terrestrial_delivery() {
        let s = nit(1, "Saorview", &[(7, 2, terrestrial_descriptor(562_000))]);
        let got = parse_nit(&s).unwrap();
        assert!(matches!(
            got.transports[0].delivery,
            Some(Delivery::Terrestrial {
                freq_khz: 562_000,
                bandwidth_khz: 8000,
                ..
            })
        ));
    }

    #[test]
    fn extended_text_parts_join_in_order_and_the_genre_comes_from_the_content_nibble() {
        let mut d = short_event_descriptor("eng", b"News", b"Short");
        d.extend(extended_event_descriptor(1, 1, "eng", b"second part"));
        d.extend(extended_event_descriptor(0, 1, "eng", b"First part."));
        d.extend(content_descriptor(4));
        d.extend(vec![0x55, 4, b'G', b'B', b'R', 13]);
        let s = eit(0x50, 100, 7, 2, &[event(1, T0, 1800, &d)]);
        let got = parse_eit(&s).unwrap();
        let e = &got.events[0];
        assert_eq!(e.extended_for(&["eng"]), Some("First part. second part"));
        assert_eq!(e.content, Some(4));
        assert_eq!(e.min_age, Some(16));
        assert_eq!(genre_label(4), "Sport");
        let plain = eit(0x50, 100, 7, 2, &[event(2, T0, 60, &short_event_descriptor("eng", b"A", b"B"))]);
        let p = &parse_eit(&plain).unwrap().events[0];
        assert_eq!(p.extended_for(&["eng"]), None);
        assert_eq!(p.content, None);
        assert_eq!(p.min_age, None);
    }

    #[test]
    fn eit_events_have_utc_times_and_language_choice() {
        let mut d = short_event_descriptor("eng", b"News", b"Headlines");
        d.extend(short_event_descriptor("gle", b"Nuacht", b"Ceannteidil"));
        let s = eit(0x50, 100, 7, 2, &[event(1, T0, 1800, &d)]);
        let got = parse_eit(&s).unwrap();
        let e = &got.events[0];
        assert_eq!(e.start, T0);
        assert_eq!(e.duration, 1800);
        assert_eq!(e.text_for(&["gle"]).unwrap().name, "Nuacht");
        assert_eq!(e.text_for(&["fra"]).unwrap().name, "News");
        assert!(!got.present_following());
    }

    #[test]
    fn dvb_text_handles_utf8_marker_and_emphasis_codes() {
        assert_eq!(decode_text(b"\x15Caf\xc3\xa9"), "Café");
        assert_eq!(decode_text(b"\x86BBC\x87 News\x8aNow"), "BBC News Now");
    }

    #[test]
    fn tdt_and_tot_give_utc_and_the_local_offset() {
        assert_eq!(parse_tdt(&tdt(T0)), Some(T0));
        let t = parse_tot(&tot(T0, 60)).unwrap();
        assert_eq!(t.utc, T0);
        assert_eq!(t.offset_minutes, Some(60));
        assert_eq!(parse_tot(&tot(T0, -90)).unwrap().offset_minutes, Some(-90));
    }

    #[test]
    fn sections_survive_packetisation_across_many_packets() {
        let events: Vec<Vec<u8>> = (0..40)
            .map(|i| {
                event(
                    i,
                    T0 + i as i64 * 600,
                    600,
                    &short_event_descriptor("eng", b"Programme with a long enough name", b"Text"),
                )
            })
            .collect();
        let s = eit(0x50, 100, 7, 2, &events);
        assert!(s.len() > 184 * 3);
        let got = read_all(PID_EIT, &s);
        assert_eq!(got.len(), 1);
        assert_eq!(parse_eit(&got[0]).unwrap().events.len(), 40);
    }

    #[test]
    fn a_corrupt_crc_is_refused() {
        let mut s = pat(7, 16, &[(100, 256)]);
        let n = s.len();
        s[n - 1] ^= 0xFF;
        assert_eq!(parse_pat(&s), None);
        let mut s = sdt(7, 2, &[(100, false, service_descriptor(1, "p", "n"))]);
        s[12] ^= 0x01;
        assert_eq!(parse_sdt(&s), None);
    }

    #[test]
    fn a_truncated_section_is_refused() {
        let s = eit(
            0x50,
            100,
            7,
            2,
            &[event(1, T0, 60, &short_event_descriptor("eng", b"A", b"B"))],
        );
        for n in 0..s.len() {
            assert_eq!(parse_eit(&s[..n]), None, "cut at {n}");
        }
    }

    fn fixtures() -> Vec<Vec<u8>> {
        let mut d = satellite_descriptor(10_847_000, 282, 1, false, 22_000);
        d.extend(lcn_descriptor(&[(100, 1)]));
        vec![
            pat(7, 16, &[(100, 256), (101, 300)]),
            pmt(
                100,
                256,
                &[
                    (0x1B, 256, vec![]),
                    (0x04, 257, vec![0x0A, 4, b'e', b'n', b'g', 0]),
                ],
                true,
            ),
            sdt(
                7,
                2,
                &[(100, false, service_descriptor(0x19, "BBC", "BBC One"))],
            ),
            nit(1, "Astra", &[(7, 2, d)]),
            eit(
                0x50,
                100,
                7,
                2,
                &[event(
                    1,
                    T0,
                    1800,
                    &short_event_descriptor("eng", b"News", b"Text"),
                )],
            ),
            tdt(T0),
            tot(T0, 60),
            bat(
                0x1004,
                "Sky Bouquet 4",
                &[(7, 2, {
                    let mut d = service_list_descriptor(&[(100, 0x19)]);
                    d.extend(sky_numbers_descriptor(1, &[(100, 0x19, 101)]));
                    d
                })],
            ),
            eit(
                0x50,
                100,
                7,
                2,
                &[event(
                    2,
                    T0,
                    600,
                    &{
                        let mut d = short_event_descriptor("eng", b"Show", b"x");
                        d.extend(crid_descriptor(&[(1, "/E"), (2, "/S")]));
                        d.extend(rating_descriptor("GBR", 5));
                        d
                    },
                )],
            ),
        ]
    }

    fn parse_everything(s: &[u8]) {
        let _ = parse_pat(s);
        let _ = parse_pmt(s);
        let _ = parse_sdt(s);
        let _ = parse_nit(s);
        let _ = parse_bat(s);
        let _ = parse_eit(s);
        let _ = parse_tdt(s);
        let _ = parse_tot(s);
    }

    #[test]
    fn mutated_fixtures_never_panic() {
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for f in fixtures() {
            for _ in 0..3000 {
                let mut s = f.clone();
                for _ in 0..(1 + next() % 4) {
                    let i = next() as usize % s.len();
                    s[i] = next() as u8;
                }
                if next() % 3 == 0 {
                    let n = next() as usize % s.len();
                    s.truncate(n);
                }
                parse_everything(&s);
                let mut fixed = s.clone();
                if fixed.len() > 8 {
                    let n = fixed.len() - 4;
                    let crc = crc32(&fixed[..n]).to_be_bytes();
                    fixed[n..].copy_from_slice(&crc);
                    let len = fixed.len() - 3;
                    fixed[1] = (fixed[1] & 0xF0) | ((len >> 8) as u8 & 0x0F);
                    fixed[2] = len as u8;
                    let n = fixed.len() - 4;
                    let crc = crc32(&fixed[..n]).to_be_bytes();
                    fixed[n..].copy_from_slice(&crc);
                    parse_everything(&fixed);
                }
            }
        }
    }

    #[test]
    fn corrupt_and_short_packets_never_panic_the_reader() {
        let mut r = SectionReader::new();
        let mut seed = 99u32;
        for _ in 0..5000 {
            let mut p = vec![0u8; PACKET];
            for b in p.iter_mut() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *b = (seed >> 24) as u8;
            }
            p[0] = 0x47;
            let _ = r.push(&p);
            let _ = r.push(&p[..100]);
        }
    }
}
