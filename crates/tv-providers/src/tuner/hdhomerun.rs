use std::net::{ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::book::{Kind, Service};
use super::scan::service_key;
use super::{FrontendCaps, System, TsStream, Tune, TunerBackend, TunerError};

pub const DISCOVER_PORT: u16 = 65001;
const TYPE_DISCOVER_REQ: u16 = 0x0002;
const TYPE_DISCOVER_RPL: u16 = 0x0003;
const TAG_DEVICE_TYPE: u8 = 0x01;
const TAG_DEVICE_ID: u8 = 0x02;
const TAG_LINEUP_URL: u8 = 0x27;
const TAG_BASE_URL: u8 = 0x2A;

fn crc32_le(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn tag(out: &mut Vec<u8>, t: u8, value: &[u8]) {
    out.push(t);
    if value.len() < 128 {
        out.push(value.len() as u8);
    } else {
        out.push((value.len() & 0x7F) as u8 | 0x80);
        out.push((value.len() >> 7) as u8);
    }
    out.extend_from_slice(value);
}

pub fn discover_request() -> Vec<u8> {
    let mut body = Vec::new();
    tag(&mut body, TAG_DEVICE_TYPE, &[0xFF; 4]);
    tag(&mut body, TAG_DEVICE_ID, &[0xFF; 4]);
    let mut out = Vec::new();
    out.extend_from_slice(&TYPE_DISCOVER_REQ.to_be_bytes());
    out.extend_from_slice(&(body.len() as u16).to_be_bytes());
    out.extend_from_slice(&body);
    let crc = crc32_le(&out);
    out.extend_from_slice(&crc.to_le_bytes());
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beacon {
    pub device_id: String,
    pub base_url: Option<String>,
    pub lineup_url: Option<String>,
    pub address: Option<String>,
}

pub fn build_reply(device_id: u32, base: &str) -> Vec<u8> {
    let mut body = Vec::new();
    tag(&mut body, TAG_DEVICE_TYPE, &1u32.to_be_bytes());
    tag(&mut body, TAG_DEVICE_ID, &device_id.to_be_bytes());
    tag(&mut body, TAG_BASE_URL, base.as_bytes());
    let mut out = Vec::new();
    out.extend_from_slice(&TYPE_DISCOVER_RPL.to_be_bytes());
    out.extend_from_slice(&(body.len() as u16).to_be_bytes());
    out.extend_from_slice(&body);
    let crc = crc32_le(&out);
    out.extend_from_slice(&crc.to_le_bytes());
    out
}

pub fn parse_reply(packet: &[u8]) -> Option<Beacon> {
    if packet.len() < 8 {
        return None;
    }
    let (body_all, crc) = packet.split_at(packet.len() - 4);
    if crc32_le(body_all).to_le_bytes() != crc {
        return None;
    }
    if u16::from_be_bytes([packet[0], packet[1]]) != TYPE_DISCOVER_RPL {
        return None;
    }
    let len = u16::from_be_bytes([packet[2], packet[3]]) as usize;
    let mut b = body_all.get(4..4 + len)?;
    let mut out = Beacon {
        device_id: String::new(),
        base_url: None,
        lineup_url: None,
        address: None,
    };
    while b.len() >= 2 {
        let t = b[0];
        let (l, skip) = if b[1] & 0x80 != 0 {
            (((b[1] & 0x7F) as usize) | ((*b.get(2)? as usize) << 7), 3)
        } else {
            (b[1] as usize, 2)
        };
        let v = b.get(skip..skip + l)?;
        match t {
            TAG_DEVICE_ID if v.len() == 4 => {
                out.device_id = format!("{:08X}", u32::from_be_bytes([v[0], v[1], v[2], v[3]]))
            }
            TAG_BASE_URL => out.base_url = Some(String::from_utf8_lossy(v).to_string()),
            TAG_LINEUP_URL => out.lineup_url = Some(String::from_utf8_lossy(v).to_string()),
            _ => {}
        }
        b = &b[skip + l..];
    }
    Some(out)
}

pub fn discover(target: &str, wait: Duration) -> Vec<Beacon> {
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    let _ = socket.set_broadcast(true);
    let Some(addr) = target.to_socket_addrs().ok().and_then(|mut a| a.next()) else {
        return Vec::new();
    };
    if socket.send_to(&discover_request(), addr).is_err() {
        return Vec::new();
    }
    let deadline = Instant::now() + wait;
    let mut found: Vec<Beacon> = Vec::new();
    let mut buf = [0u8; 2048];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        if socket
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .is_err()
        {
            break;
        }
        let Ok((n, from)) = socket.recv_from(&mut buf) else {
            break;
        };
        if let Some(mut b) = parse_reply(&buf[..n]) {
            if b.base_url.is_none() {
                b.base_url = Some(format!("http://{}", from.ip()));
            }
            b.address = Some(from.ip().to_string());
            if !found.iter().any(|f| f.device_id == b.device_id) {
                found.push(b);
            }
        }
    }
    found
}

pub fn parse_discover_json(text: &str) -> Option<(String, u32)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let model = v["ModelNumber"].as_str().or(v["FriendlyName"].as_str())?;
    Some((
        model.to_string(),
        v["TunerCount"].as_u64().unwrap_or(1) as u32,
    ))
}

pub fn parse_lineup(text: &str, device: &str) -> Vec<Service> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut next = 1u32;
    for it in items {
        let Some(url) = it["URL"].as_str() else {
            continue;
        };
        let guide = it["GuideNumber"].as_str().unwrap_or("");
        let number = guide
            .split('.')
            .next()
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or_else(|| {
                let n = next;
                next += 1;
                n
            });
        let name = it["GuideName"].as_str().unwrap_or(guide).to_string();
        let sid = guide.replace('.', "").parse::<u32>().unwrap_or(number) as u16;
        let video = it["VideoCodec"].as_str().is_some() || it.get("VideoCodec").is_none();
        out.push(Service {
            key: service_key(0, fnv16(device), sid) + &format!("-{}", guide.replace('.', "_")),
            name,
            number,
            kind: if video { Kind::Tv } else { Kind::Radio },
            scrambled: it["DRM"].as_u64() == Some(1),
            service_id: sid,
            tune: None,
            pids: Vec::new(),
            url: Some(url.to_string()),
        });
    }
    out
}

fn fnv16(s: &str) -> u16 {
    let mut h: u32 = 0x811c9dc5;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    (h ^ (h >> 16)) as u16
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanStatus {
    pub in_progress: bool,
    pub possible: bool,
    pub source: String,
    pub found: u32,
}

pub fn parse_scan_status(text: &str) -> Option<ScanStatus> {
    let v: Value = serde_json::from_str(text).ok()?;
    Some(ScanStatus {
        in_progress: v["ScanInProgress"].as_u64().unwrap_or(0) != 0,
        possible: v["ScanPossible"].as_u64().unwrap_or(0) != 0,
        source: v["Source"].as_str().unwrap_or("").to_string(),
        found: v["Found"].as_u64().unwrap_or(0) as u32,
    })
}

pub struct HdHomeRun {
    base: String,
    timeout: Duration,
}

impl HdHomeRun {
    pub fn new(address: &str) -> HdHomeRun {
        let t = address.trim().trim_end_matches('/');
        let base = if t.starts_with("http://") || t.starts_with("https://") {
            t.to_string()
        } else {
            format!("http://{t}")
        };
        HdHomeRun {
            base,
            timeout: Duration::from_secs(5),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> HdHomeRun {
        self.timeout = timeout;
        self
    }

    fn agent(&self) -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .build()
            .into()
    }

    fn get(&self, path: &str) -> Result<String, TunerError> {
        let mut r = self
            .agent()
            .get(&format!("{}{path}", self.base))
            .call()
            .map_err(|e| match e {
                ureq::Error::Timeout(_) => TunerError::Timeout,
                other => TunerError::Unreachable(tv_core::redact::hide_urls(&other.to_string())),
            })?;
        r.body_mut()
            .with_config()
            .limit(8 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| TunerError::Unreachable(e.to_string()))
    }

    pub fn scan_status(&self) -> Result<ScanStatus, TunerError> {
        parse_scan_status(&self.get("/lineup_status.json")?)
            .ok_or_else(|| TunerError::Protocol("lineup_status.json".into()))
    }
}

impl TunerBackend for HdHomeRun {
    fn kind(&self) -> &'static str {
        "hdhomerun"
    }

    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        let (_, tuners) = parse_discover_json(&self.get("/discover.json")?)
            .ok_or_else(|| TunerError::Protocol("not an HDHomeRun".into()))?;
        Ok(FrontendCaps {
            systems: vec![(System::DvbT, tuners)],
        })
    }

    fn open(&self, _tune: &Tune, _pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        Err(TunerError::Refused(
            "an HDHomeRun is read through its own lineup".into(),
        ))
    }

    fn stream_url(&self, _tune: &Tune, _pids: &[u16]) -> String {
        self.base.clone()
    }

    fn lineup(&self) -> Result<Option<Vec<Service>>, TunerError> {
        let text = self.get("/lineup.json")?;
        Ok(Some(parse_lineup(&text, &self.base)))
    }

    fn frontends(&self) -> Result<Vec<super::status::FrontendStatus>, TunerError> {
        let text = self.get("/status.json")?;
        Ok(super::status::parse_hdhomerun_status(&text))
    }

    fn rescan(&self) -> Result<String, TunerError> {
        let status = self.scan_status()?;
        if status.in_progress {
            return Ok("The device is already scanning".into());
        }
        if !status.possible {
            return Err(TunerError::Refused("this device cannot scan".into()));
        }
        self.agent()
            .post(&format!("{}/lineup.post?scan=start", self.base))
            .send_empty()
            .map_err(|e| TunerError::Unreachable(tv_core::redact::hide_urls(&e.to_string())))?;
        Ok("The device started a scan".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINEUP: &str = r#"[
{"GuideNumber":"1.1","GuideName":"RTE One","VideoCodec":"MPEG2","AudioCodec":"AC3","HD":1,"URL":"http://192.168.1.60:5004/auto/v1.1"},
{"GuideNumber":"2","GuideName":"Pay","DRM":1,"URL":"http://192.168.1.60:5004/auto/v2"},
{"GuideNumber":"711","GuideName":"Radio","AudioCodec":"AAC","URL":"http://192.168.1.60:5004/auto/v711"},
{"GuideName":"No url"}]"#;

    #[test]
    fn discover_request_and_reply_round_trip_with_crc() {
        let req = discover_request();
        assert_eq!(&req[..2], &[0, 2]);
        assert_eq!(
            crc32_le(&req[..req.len() - 4]).to_le_bytes(),
            req[req.len() - 4..]
        );
        let reply = build_reply(0x1012_3456, "http://192.168.1.60:80");
        let b = parse_reply(&reply).unwrap();
        assert_eq!(b.device_id, "10123456");
        assert_eq!(b.base_url.as_deref(), Some("http://192.168.1.60:80"));
        let mut bad = reply.clone();
        bad[6] ^= 1;
        assert_eq!(parse_reply(&bad), None);
        assert_eq!(parse_reply(&reply[..5]), None);
    }

    #[test]
    fn the_lineup_unverified_against_a_device_gives_urls_numbers_and_the_drm_flag() {
        let l = parse_lineup(LINEUP, "http://x");
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].name, "RTE One");
        assert_eq!(l[0].number, 1);
        assert_eq!(
            l[0].url.as_deref(),
            Some("http://192.168.1.60:5004/auto/v1.1")
        );
        assert!(!l[0].scrambled);
        assert!(l[1].scrambled);
        assert_eq!(l[2].number, 711);
        let keys: std::collections::HashSet<_> = l.iter().map(|s| &s.key).collect();
        assert_eq!(keys.len(), 3);
    }

    #[test]
    fn lineup_status_ignores_unknown_fields_and_defaults_missing_ones() {
        let s = parse_scan_status(r#"{"Extra":[1,2],"ScanPossible":1}"#).unwrap();
        assert!(s.possible && !s.in_progress && s.found == 0 && s.source.is_empty());
    }

    #[test]
    fn scan_status_unverified_against_a_device_is_read() {
        let s = parse_scan_status(
            r#"{"ScanInProgress":1,"ScanPossible":1,"Source":"Antenna","Found":12}"#,
        )
        .unwrap();
        assert!(s.in_progress && s.possible);
        assert_eq!(s.found, 12);
        assert_eq!(parse_scan_status("x"), None);
    }

    #[test]
    fn device_json_gives_model_and_tuner_count() {
        assert_eq!(
            parse_discover_json(r#"{"ModelNumber":"HDHR5-4K","TunerCount":4}"#),
            Some(("HDHR5-4K".to_string(), 4))
        );
    }
}
