use std::net::{SocketAddr, ToSocketAddrs};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use tv_core::sources::{Found, Sweep, Values};

use crate::lan;

pub const PORTS: [u16; 9] = [8096, 8920, 32469, 8200, 9000, 32400, 8080, 9090, 1900];
const WAIT: Duration = Duration::from_secs(2);
const DESCRIPTION_PATHS: [&str; 4] = [
    "/rootDesc.xml",
    "/DeviceDescription.xml",
    "/desc.xml",
    "/description.xml",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    Jellyfin { url: String, name: String },
    Emby { url: String, name: String },
    Upnp { location: String },
    Plex { port: u16 },
    Kodi { port: u16 },
}

pub fn split_address(text: &str) -> (String, Option<u16>) {
    let t = text.trim();
    let t = t.split("://").nth(1).unwrap_or(t);
    let t = t.split('/').next().unwrap_or(t);
    match t.rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok() => (h.to_string(), p.parse().ok()),
        _ => (t.to_string(), None),
    }
}

pub fn classify_info(url: &str, body: &str) -> Option<Hit> {
    let v: Value = serde_json::from_str(body).ok()?;
    let name = v["ServerName"].as_str()?.to_string();
    let version = v["Version"].as_str()?;
    let product = v["ProductName"].as_str().unwrap_or("").to_lowercase();
    let url = url.to_string();
    if product.contains("jellyfin") || (product.is_empty() && version.starts_with("10.")) {
        Some(Hit::Jellyfin { url, name })
    } else {
        Some(Hit::Emby { url, name })
    }
}

fn get(agent: &ureq::Agent, url: &str) -> Option<String> {
    agent.get(url).call().ok()?.body_mut().read_to_string().ok()
}

fn media_server(agent: &ureq::Agent, host: &str, port: u16) -> Option<Hit> {
    for scheme in ["http", "https"] {
        if scheme == "https" && port != 8920 && port != 443 {
            continue;
        }
        if scheme == "http" && port == 8920 {
            continue;
        }
        let base = format!("{scheme}://{host}:{port}");
        for path in ["/System/Info/Public", "/emby/System/Info/Public"] {
            if let Some(body) = get(agent, &format!("{base}{path}"))
                && let Some(hit) = classify_info(&base, &body)
            {
                return Some(hit);
            }
        }
    }
    None
}

fn upnp(agent: &ureq::Agent, host: &str, port: u16) -> Option<Hit> {
    for path in DESCRIPTION_PATHS {
        let location = format!("http://{host}:{port}{path}");
        if let Some(body) = get(agent, &location)
            && body.contains("urn:schemas-upnp-org:device-1-0")
        {
            return Some(Hit::Upnp { location });
        }
    }
    None
}

fn plex(agent: &ureq::Agent, host: &str, port: u16) -> Option<Hit> {
    let body = get(agent, &format!("http://{host}:{port}/identity"))?;
    body.contains("machineIdentifier")
        .then_some(Hit::Plex { port })
}

fn kodi(agent: &ureq::Agent, host: &str, port: u16) -> Option<Hit> {
    let body = get(agent, &format!("http://{host}:{port}/"))?;
    body.to_lowercase()
        .contains("kodi")
        .then_some(Hit::Kodi { port })
}

fn ssdp_unicast(host: &str) -> Vec<Hit> {
    let Some(addr) = (host, 1900u16)
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
        .map(|a: SocketAddr| a)
    else {
        return Vec::new();
    };
    let routes = lan::routes_for(addr, &[]);
    lan::exchange(
        &routes,
        &crate::dlna::search_requests(),
        WAIT,
        Duration::from_millis(300),
        2,
    )
    .into_iter()
    .filter_map(|r| crate::dlna::location_of(&String::from_utf8_lossy(&r.bytes), false))
    .map(|location| Hit::Upnp { location })
    .collect()
}

pub fn identify(address: &str) -> (Vec<Hit>, Vec<u16>) {
    let (host, only) = split_address(address);
    let ports: Vec<u16> = match only {
        Some(p) => vec![p],
        None => PORTS.to_vec(),
    };
    let agent = crate::http::agent_with_deadline(WAIT);
    let token = lan::Token::current();
    let mut hits: Vec<Hit> = thread::scope(|s| {
        let mut handles = Vec::new();
        for port in ports.iter().copied().filter(|p| *p != 1900) {
            let (agent, host) = (&agent, host.as_str());
            handles.push(s.spawn(move || {
                let mut out = Vec::new();
                if let Some(h) = media_server(agent, host, port) {
                    out.push(h);
                } else if let Some(h) = upnp(agent, host, port) {
                    out.push(h);
                } else if let Some(h) = plex(agent, host, port) {
                    out.push(h);
                } else if let Some(h) = kodi(agent, host, port) {
                    out.push(h);
                }
                out
            }));
        }
        if ports.contains(&1900) {
            let host = host.as_str();
            handles.push(s.spawn(move || token.enter(|| ssdp_unicast(host))));
        }
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    hits.dedup();
    (hits, ports)
}

pub fn sweep_for(address: &str, kind: &str) -> Sweep {
    let (hits, ports) = identify(address);
    let (host, _) = split_address(address);
    let mut sweep = Sweep {
        routes: vec![format!("ports {}", describe_ports(&ports))],
        ..Sweep::default()
    };
    let mut locations: Vec<String> = Vec::new();
    for hit in &hits {
        let own = match hit {
            Hit::Jellyfin { url, name } if kind == "jellyfin" => Some((url, name)),
            Hit::Emby { url, name } if kind == "emby" => Some((url, name)),
            _ => None,
        };
        if let Some((url, name)) = own {
            let mut values = Values::new();
            values.insert("url".into(), url.clone());
            values.insert("name".into(), name.clone());
            sweep.found.push(Found {
                label: name.clone(),
                detail: url.clone(),
                values,
            });
            sweep.found_by.push("address".into());
            continue;
        }
        match hit {
            Hit::Jellyfin { url, .. } => sweep
                .rejected
                .push(format!("{url}: a Jellyfin server, add it as Jellyfin")),
            Hit::Emby { url, .. } => sweep
                .rejected
                .push(format!("{url}: an Emby server, add it as Emby")),
            Hit::Upnp { location } => locations.push(location.clone()),
            Hit::Plex { port } => sweep.rejected.push(format!(
                "{host}:{port}: a Plex server, which tvbench does not read"
            )),
            Hit::Kodi { port } => sweep.rejected.push(format!(
                "{host}:{port}: a Kodi web interface, not a media library"
            )),
        }
    }
    sweep.answered = hits.len();
    if kind == "dlna" {
        locations.sort();
        locations.dedup();
        let vetted = crate::dlna_scan::vet_all(locations).into_sweep();
        sweep.found.extend(vetted.found);
        sweep.found_by.extend(vetted.found_by.iter().map(|_| "address".to_string()));
        sweep.rejected.extend(vetted.rejected);
    } else if !locations.is_empty() {
        sweep
            .rejected
            .push(format!("{host}: a UPnP device, add it as a DLNA server"));
    }
    sweep
}

pub fn describe_ports(ports: &[u16]) -> String {
    ports
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_split_into_host_and_optional_port() {
        assert_eq!(split_address("10.0.0.5"), ("10.0.0.5".into(), None));
        assert_eq!(
            split_address("http://nas.local:8096/web"),
            ("nas.local".into(), Some(8096))
        );
    }

    #[test]
    fn public_info_tells_jellyfin_from_emby() {
        let j =
            r#"{"ServerName":"Den","Version":"10.9.1","ProductName":"Jellyfin Server","Id":"a"}"#;
        let e = r#"{"ServerName":"Study","Version":"4.8.3.0","Id":"b"}"#;
        assert!(matches!(
            classify_info("http://h:8096", j),
            Some(Hit::Jellyfin { .. })
        ));
        assert!(matches!(
            classify_info("http://h:8096", e),
            Some(Hit::Emby { .. })
        ));
        assert!(classify_info("http://h", "<html>").is_none());
    }
}
