use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::thread;
use std::time::Duration;

use roxmltree::{Document, Node};
use tv_core::provider::{ProviderError, ProviderResult};

use crate::dlna::{
    BROWSE_UNANSWERED, DESCRIPTION_UNREADABLE, NO_LIBRARY, browse_probe, explain, join_url, plain,
    text_of,
};
use crate::http::map_err;
use crate::lan;

const MEDIA_SERVER: &str = "urn:schemas-upnp-org:device:MediaServer";
const SATIP: &str = "SatIPServer";
const DESCRIPTION_WAIT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Description {
    pub device_type: String,
    pub friendly_name: String,
    pub manufacturer: String,
    pub model: String,
    pub icon: Option<String>,
    pub control: Option<String>,
}

fn direct<'a>(n: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
        .and_then(|c| c.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn has_directory(device: Node<'_, '_>) -> Option<String> {
    let list = device
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "serviceList")?;
    list.children()
        .filter(|c| c.is_element() && c.tag_name().name() == "service")
        .find(|s| direct(*s, "serviceType").is_some_and(|t| t.contains("ContentDirectory")))
        .map(|s| direct(s, "controlURL").unwrap_or("").to_string())
}

fn largest_png(device: Node<'_, '_>) -> Option<String> {
    let list = device
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "iconList")?;
    list.children()
        .filter(|c| c.is_element() && c.tag_name().name() == "icon")
        .filter(|i| direct(*i, "mimetype") == Some("image/png"))
        .filter_map(|i| {
            let w: u32 = direct(i, "width")?.parse().ok()?;
            let h: u32 = direct(i, "height")?.parse().ok()?;
            Some((w * h, direct(i, "url")?.to_string()))
        })
        .max_by_key(|(area, _)| *area)
        .map(|(_, url)| url)
}

pub fn parse(location: &str, xml: &str) -> ProviderResult<Description> {
    let doc = Document::parse(xml)
        .map_err(|_| ProviderError::Other(DESCRIPTION_UNREADABLE.to_string()))?;
    let root = doc.root_element();
    let device = root
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "device")
        .ok_or_else(|| ProviderError::Other(DESCRIPTION_UNREADABLE.to_string()))?;
    let base = text_of(root, "URLBase")
        .map(str::to_string)
        .unwrap_or_else(|| location.to_string());
    let own = has_directory(device);
    Ok(Description {
        device_type: direct(device, "deviceType").unwrap_or("").to_string(),
        friendly_name: direct(device, "friendlyName").unwrap_or("").to_string(),
        manufacturer: direct(device, "manufacturer").unwrap_or("").to_string(),
        model: direct(device, "modelName").unwrap_or("").to_string(),
        icon: largest_png(device).map(|u| join_url(&base, &u)),
        control: own.filter(|c| !c.is_empty()).map(|c| join_url(&base, &c)),
    })
}

pub fn host_of(location: &str) -> String {
    location
        .split("://")
        .nth(1)
        .and_then(|h| h.split('/').next())
        .map(|h| h.rsplit_once(':').map(|(a, _)| a).unwrap_or(h))
        .unwrap_or("")
        .to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    pub host: String,
    pub location: String,
    pub icon: Option<String>,
}

impl Device {
    pub fn detail(&self) -> String {
        let make = if self
            .model
            .to_lowercase()
            .contains(&self.manufacturer.to_lowercase())
        {
            self.model.clone()
        } else {
            format!("{} {}", self.manufacturer, self.model)
        };
        let make = make.trim();
        if make.is_empty() || make == self.name {
            self.host.clone()
        } else {
            format!("{make}, {}", self.host)
        }
    }
}

fn device_of(location: &str, d: &Description) -> Device {
    let host = host_of(location);
    Device {
        name: if d.friendly_name.is_empty() {
            host.clone()
        } else {
            d.friendly_name.clone()
        },
        manufacturer: d.manufacturer.clone(),
        model: d.model.clone(),
        host,
        location: location.to_string(),
        icon: d.icon.clone(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Library(Device),
    Tuner(Device),
    Rejected(Device, String),
    Unreadable(String, String),
}

pub fn judge_description(
    description: &Description,
    device: Device,
) -> Result<Verdict, Box<(Device, bool)>> {
    if description.device_type.contains(SATIP) {
        return Ok(Verdict::Tuner(device));
    }
    if description.control.is_none() {
        return Ok(Verdict::Rejected(device, NO_LIBRARY.to_string()));
    }
    let declared = description.device_type.starts_with(MEDIA_SERVER);
    Err(Box::new((device, !declared)))
}

pub fn vet(agent: &ureq::Agent, location: &str) -> Verdict {
    match fetch(agent, location) {
        Ok(xml) => judge(agent, location, &xml),
        Err(e) => Verdict::Unreadable(host_of(location), explain(&e)),
    }
}

fn judge(agent: &ureq::Agent, location: &str, xml: &str) -> Verdict {
    let description = match parse(location, xml) {
        Ok(d) => d,
        Err(e) => return Verdict::Unreadable(host_of(location), explain(&e)),
    };
    let device = device_of(location, &description);
    match judge_description(&description, device) {
        Ok(v) => v,
        Err(boxed) => {
            let (device, needs_items) = *boxed;
            let control = description.control.unwrap_or_default();
            match browse_probe(agent, &control, "0").map_err(plain) {
                Ok(n) if n > 0 || !needs_items => Verdict::Library(device),
                Ok(_) => Verdict::Rejected(device, NO_LIBRARY.into()),
                Err(e) => Verdict::Rejected(device, explain(&e)),
            }
        }
    }
}

fn fetch(agent: &ureq::Agent, location: &str) -> ProviderResult<String> {
    let mut resp = agent.get(location).call().map_err(map_err)?;
    if !resp.status().is_success() {
        return Err(ProviderError::Other(BROWSE_UNANSWERED.to_string()));
    }
    resp.body_mut()
        .read_to_string()
        .map_err(|_| ProviderError::Other(DESCRIPTION_UNREADABLE.to_string()))
}

pub fn quick_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(DESCRIPTION_WAIT))
        .http_status_as_error(false)
        .build()
        .into()
}

impl Survey {
    pub fn into_sweep(self) -> tv_core::sources::Sweep {
        use tv_core::sources::{Found, Sweep, Values};
        let found = self
            .libraries
            .iter()
            .map(|d| {
                let mut values = Values::new();
                values.insert("url".into(), d.location.clone());
                values.insert("name".into(), d.name.clone());
                if let Some(i) = &d.icon {
                    values.insert("icon_url".into(), i.clone());
                }
                Found {
                    label: d.name.clone(),
                    detail: d.detail(),
                    values,
                }
            })
            .collect();
        let found_by = vec!["SSDP".to_string(); self.libraries.len()];
        Sweep {
            answered: self.answered,
            found,
            found_by,
            rejected: self
                .rejected
                .iter()
                .map(|(who, why)| format!("{who}: {}", short_reason(why)))
                .collect(),
            routes: self.routes,
        }
    }
}

pub fn short_reason(why: &str) -> String {
    if why == NO_LIBRARY {
        return "no media library".to_string();
    }
    why.to_string()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Survey {
    pub answered: usize,
    pub libraries: Vec<Device>,
    pub tuners: Vec<Device>,
    pub rejected: Vec<(String, String)>,
    pub routes: Vec<String>,
}

pub fn vet_all(locations: Vec<String>) -> Survey {
    let agent = quick_agent();
    let verdicts: Vec<Verdict> = thread::scope(|s| {
        let handles: Vec<_> = locations
            .iter()
            .map(|l| {
                let agent = &agent;
                s.spawn(move || vet(agent, l))
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let mut out = Survey {
        answered: locations.len(),
        ..Survey::default()
    };
    for v in verdicts {
        match v {
            Verdict::Library(d) => out.libraries.push(d),
            Verdict::Tuner(d) => out.tuners.push(d),
            Verdict::Rejected(d, why) => out.rejected.push((d.name, why)),
            Verdict::Unreadable(host, why) => out.rejected.push((host, why)),
        }
    }
    out
}

pub fn survey(target: &str, wait: Duration) -> Survey {
    let Some(addr) = target
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
        .map(|a: SocketAddr| a)
    else {
        return Survey::default();
    };
    let ifaces = lan::interfaces();
    let routes = lan::routes_for(addr, &ifaces);
    let multicast = matches!(addr.ip(), std::net::IpAddr::V4(a) if a.is_multicast());
    let token = lan::Token::current();
    let (mut found, heard) = thread::scope(|s| {
        let listener = multicast.then(|| {
            let ifaces = &ifaces;
            s.spawn(move || {
                token.enter(|| {
                    lan::listen(Ipv4Addr::new(239, 255, 255, 250), 1900, ifaces, wait)
                })
            })
        });
        let found = crate::dlna::discover_on(&routes, wait);
        let heard = listener.and_then(|h| h.join().ok()).unwrap_or_default();
        (found, heard)
    });
    for r in heard {
        let text = String::from_utf8_lossy(&r.bytes);
        if text.starts_with("NOTIFY")
            && let Some(location) = crate::dlna::location_of(&text, true)
            && !found.iter().any(|f| f.location == location)
        {
            found.push(crate::dlna::Found { location });
        }
    }
    let mut s = vet_all(found.into_iter().map(|f| f.location).collect());
    s.routes = routes.iter().map(|r| r.bind.to_string()).collect();
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SATIP_XML: &str = include_str!("../tests/fixtures/dlna/minisatip.xml");
    const MARANTZ_XML: &str = include_str!("../tests/fixtures/dlna/marantz_nr1711.xml");

    #[test]
    fn the_real_minisatip_description_is_a_tuner_with_a_120_pixel_icon() {
        let d = parse("http://192.0.2.228:8875/desc.xml", SATIP_XML).unwrap();
        assert_eq!(d.friendly_name, "minisatip");
        assert_eq!(d.manufacturer, "cata");
        assert_eq!(d.icon.as_deref(), Some("http://192.0.2.228:8875/lr.png"));
        assert!(d.control.is_none());
        let dev = device_of("http://192.0.2.228:8875/desc.xml", &d);
        assert!(matches!(judge_description(&d, dev), Ok(Verdict::Tuner(_))));
    }

    #[test]
    fn the_real_marantz_description_is_rejected_for_having_no_library() {
        let loc = "http://192.0.2.174:60006/upnp/desc/aios_device/aios_device.xml";
        let d = parse(loc, MARANTZ_XML).unwrap();
        assert_eq!(d.friendly_name, "Marantz NR1711");
        assert!(d.control.is_none());
        let dev = device_of(loc, &d);
        match judge_description(&d, dev) {
            Ok(Verdict::Rejected(dev, why)) => {
                assert_eq!(dev.name, "Marantz NR1711");
                assert!(why.contains("no media library"), "{why}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_device_is_described_by_its_maker_model_and_address() {
        let d = Device {
            name: "Attic".into(),
            manufacturer: "Acme".into(),
            model: "Box 2".into(),
            host: "10.0.0.4".into(),
            location: String::new(),
            icon: None,
        };
        assert_eq!(d.detail(), "Acme Box 2, 10.0.0.4");
    }

    #[test]
    fn garbage_is_unreadable() {
        assert!(parse("http://h/d.xml", "<nope").is_err());
        assert!(parse("http://h/d.xml", "<root/>").is_err());
    }
}
