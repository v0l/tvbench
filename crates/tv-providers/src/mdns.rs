use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use crate::lan::{self, Iface};

pub const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
pub const PORT: u16 = 5353;
pub const SERVICES: [&str; 3] = [
    "_jellyfin._tcp.local",
    "_emby._tcp.local",
    "_http._tcp.local",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub kind: &'static str,
    pub name: String,
    pub host: Ipv4Addr,
    pub port: u16,
}

pub fn question(service: &str) -> Vec<u8> {
    let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in service.split('.') {
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.extend_from_slice(&[0, 0, 12, 0, 1]);
    q
}

fn be16(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]) as usize)
}

fn read_name(b: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut end = None;
    for _ in 0..64 {
        let len = *b.get(at)? as usize;
        if len == 0 {
            return Some((out, end.unwrap_or(at + 1)));
        }
        if len & 0xc0 == 0xc0 {
            let to = ((len & 0x3f) << 8) | *b.get(at + 1)? as usize;
            end.get_or_insert(at + 2);
            at = to;
            continue;
        }
        let label = b.get(at + 1..at + 1 + len)?;
        if !out.is_empty() {
            out.push('.');
        }
        out.push_str(&String::from_utf8_lossy(label));
        at += 1 + len;
    }
    None
}

struct Records {
    ptr: Vec<(String, String)>,
    srv: Vec<(String, u16)>,
}

fn records(b: &[u8]) -> Option<Records> {
    let (qd, an, ns, ar) = (be16(b, 4)?, be16(b, 6)?, be16(b, 8)?, be16(b, 10)?);
    let mut at = 12;
    for _ in 0..qd {
        at = read_name(b, at)?.1 + 4;
    }
    let mut out = Records {
        ptr: Vec::new(),
        srv: Vec::new(),
    };
    for _ in 0..(an + ns + ar) {
        let (name, next) = read_name(b, at)?;
        let ty = be16(b, next)?;
        let len = be16(b, next + 8)?;
        let data = next + 10;
        match ty {
            12 => {
                let (target, _) = read_name(b, data)?;
                out.ptr.push((name, target));
            }
            33 => out.srv.push((name, be16(b, data + 4)? as u16)),
            _ => {}
        }
        at = data + len;
    }
    Some(out)
}

fn kind_of(service: &str, instance: &str) -> Option<&'static str> {
    let low = instance.to_ascii_lowercase();
    if service.starts_with("_jellyfin.")
        || (service.starts_with("_http.") && low.contains("jellyfin"))
    {
        Some("jellyfin")
    } else if service.starts_with("_emby.")
        || (service.starts_with("_http.") && low.contains("emby"))
    {
        Some("emby")
    } else {
        None
    }
}

pub fn parse_answer(bytes: &[u8], from: Ipv4Addr) -> Vec<Service> {
    let Some(r) = records(bytes) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (service, instance) in &r.ptr {
        let Some(kind) = kind_of(service, instance) else {
            continue;
        };
        let Some((_, port)) = r.srv.iter().find(|(n, _)| n == instance) else {
            continue;
        };
        let name = instance
            .strip_suffix(&format!(".{service}"))
            .unwrap_or(instance)
            .to_string();
        out.push(Service {
            kind,
            name,
            host: from,
            port: *port,
        });
    }
    out
}

pub fn find(ifaces: &[Iface], wait: Duration) -> Vec<Service> {
    let target = SocketAddr::from((GROUP, PORT));
    let routes = lan::routes_for(target, ifaces);
    let payloads: Vec<Vec<u8>> = SERVICES.iter().map(|s| question(s)).collect();
    exchange_services(&routes, &payloads, wait)
}

pub fn exchange_services(
    routes: &[lan::Route],
    payloads: &[Vec<u8>],
    wait: Duration,
) -> Vec<Service> {
    let mut out: Vec<Service> = Vec::new();
    for reply in lan::exchange(routes, payloads, wait, Duration::from_millis(400), 2) {
        let SocketAddr::V4(from) = reply.from else {
            continue;
        };
        for s in parse_answer(&reply.bytes, *from.ip()) {
            if !out.iter().any(|o| o.host == s.host && o.port == s.port) {
                out.push(s);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> Vec<u8> {
        let mut v = Vec::new();
        for l in s.split('.') {
            v.push(l.len() as u8);
            v.extend_from_slice(l.as_bytes());
        }
        v.push(0);
        v
    }

    pub fn answer(service: &str, instance: &str, port: u16) -> Vec<u8> {
        let full = format!("{instance}.{service}");
        let mut v = vec![0, 0, 0x84, 0, 0, 0, 0, 2, 0, 0, 0, 0];
        v.extend(name(service));
        v.extend_from_slice(&[0, 12, 0, 1, 0, 0, 0, 120]);
        let target = name(&full);
        v.extend_from_slice(&(target.len() as u16).to_be_bytes());
        v.extend(&target);
        v.extend(name(&full));
        v.extend_from_slice(&[0, 33, 0, 1, 0, 0, 0, 120]);
        let mut srv = vec![0, 0, 0, 0];
        srv.extend_from_slice(&port.to_be_bytes());
        srv.extend(name("box.local"));
        v.extend_from_slice(&(srv.len() as u16).to_be_bytes());
        v.extend(srv);
        v
    }

    #[test]
    fn a_jellyfin_answer_gives_the_sender_and_the_srv_port() {
        let from: Ipv4Addr = "10.0.0.9".parse().unwrap();
        let s = parse_answer(&answer("_jellyfin._tcp.local", "Den", 8096), from);
        assert_eq!(
            s,
            vec![Service {
                kind: "jellyfin",
                name: "Den".into(),
                host: from,
                port: 8096
            }]
        );
    }

    #[test]
    fn plain_web_servers_are_ignored_unless_named_for_a_media_server() {
        let from: Ipv4Addr = "10.0.0.9".parse().unwrap();
        assert!(parse_answer(&answer("_http._tcp.local", "Printer", 80), from).is_empty());
        let s = parse_answer(&answer("_http._tcp.local", "Emby Study", 8096), from);
        assert_eq!(s[0].kind, "emby");
    }

    #[test]
    fn garbage_is_ignored() {
        assert!(parse_answer(&[1, 2, 3], Ipv4Addr::LOCALHOST).is_empty());
        assert!(parse_answer(&[0; 40], Ipv4Addr::LOCALHOST).is_empty());
    }

    #[test]
    fn the_question_asks_for_a_ptr_record() {
        let q = question("_jellyfin._tcp.local");
        assert_eq!(&q[12..13], &[9]);
        assert_eq!(&q[q.len() - 4..], &[0, 12, 0, 1]);
    }
}
