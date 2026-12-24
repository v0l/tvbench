use std::net::Ipv4Addr;
use std::time::Duration;

use crate::netctl::{Reply, Request};
use crate::netengine::split_fields;
use crate::network::{NetworkState, NetworkStatus};

pub const SCAN_SETTLE: Duration = Duration::from_secs(5);
pub const NMCLI_SCAN_LIMIT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ethernet,
    Wifi,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Ethernet => "Ethernet",
            Kind::Wifi => "Wi-Fi",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IfaceInfo {
    pub name: String,
    pub kind: Kind,
    pub connected: bool,
    pub state: String,
    pub link: bool,
    pub speed_mbps: Option<u32>,
    pub ssid: Option<String>,
    pub signal_pct: Option<u8>,
    pub signal_dbm: Option<i32>,
    pub addr: Option<(Ipv4Addr, u8)>,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    pub mac: String,
    pub profile: Option<String>,
}

impl IfaceInfo {
    pub fn blank(name: &str, kind: Kind) -> IfaceInfo {
        IfaceInfo {
            name: name.into(),
            kind,
            connected: false,
            state: String::new(),
            link: false,
            speed_mbps: None,
            ssid: None,
            signal_pct: None,
            signal_dbm: None,
            addr: None,
            gateway: None,
            dns: Vec::new(),
            mac: String::new(),
            profile: None,
        }
    }

    pub fn address_text(&self) -> String {
        match self.addr {
            Some((a, p)) => format!("{a}/{p}"),
            None => "none".into(),
        }
    }

    pub fn link_text(&self) -> String {
        match (self.kind, self.link, self.connected) {
            (Kind::Ethernet, false, _) => "Cable unplugged".into(),
            (Kind::Ethernet, true, false) => "Cable plugged in, not connected".into(),
            (Kind::Ethernet, true, true) => match self.speed_mbps {
                Some(s) => format!("Connected, {s} Mb/s"),
                None => "Connected".into(),
            },
            (Kind::Wifi, _, true) => match (&self.ssid, self.signal_pct, self.signal_dbm) {
                (Some(s), Some(p), Some(d)) => format!("{s}, {d} dBm, {p}%"),
                (Some(s), Some(p), None) => format!("{s}, {p}%"),
                (Some(s), _, _) => s.clone(),
                _ => "Connected".into(),
            },
            (Kind::Wifi, _, false) => "Not connected".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetSnapshot {
    pub ifaces: Vec<IfaceInfo>,
    pub hostname: String,
    pub saved: Vec<String>,
}

impl NetSnapshot {
    pub fn active(&self) -> Option<&IfaceInfo> {
        self.ifaces
            .iter()
            .filter(|i| i.connected && i.addr.is_some())
            .min_by_key(|i| match i.kind {
                Kind::Ethernet => 0,
                Kind::Wifi => 1,
            })
    }

    pub fn wifi(&self) -> Option<&IfaceInfo> {
        self.ifaces.iter().find(|i| i.kind == Kind::Wifi)
    }

    pub fn is_saved(&self, ssid: &str) -> bool {
        self.saved.iter().any(|s| s == ssid)
    }
}

pub fn summary(state: &NetworkState, snap: Option<&NetSnapshot>) -> String {
    match state.status() {
        NetworkStatus::Down(why) => format!("No network: {}", why.detail().to_lowercase()),
        NetworkStatus::Up => {
            let from_snapshot = snap.and_then(|s| s.active());
            if let Some(i) = from_snapshot
                && let Some((a, _)) = i.addr
            {
                return match i.kind {
                    Kind::Ethernet => format!("Connected by cable, {a}"),
                    Kind::Wifi => match &i.ssid {
                        Some(s) => format!("Connected to {s}, {a}"),
                        None => format!("Connected by Wi-Fi, {a}"),
                    },
                };
            }
            let a = state.addresses.first();
            let wireless = state
                .ifaces
                .iter()
                .find(|i| i.carrier && i.up && state.default_via.contains(&i.name))
                .map(|i| i.wireless)
                .unwrap_or(false);
            match (a, wireless) {
                (Some(a), false) => format!("Connected by cable, {a}"),
                (Some(a), true) => format!("Connected by Wi-Fi, {a}"),
                (None, _) => "Connected".into(),
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiAp {
    pub ssid: String,
    pub signal: u8,
    pub secured: bool,
    pub in_use: bool,
    pub saved: bool,
}

pub fn parse_wifi_list(output: &str, saved: &[String]) -> Vec<WifiAp> {
    let mut out: Vec<WifiAp> = Vec::new();
    for line in output.lines() {
        let f = split_fields(line);
        if f.len() < 4 {
            continue;
        }
        let ssid = f[1].clone();
        if ssid.trim().is_empty() {
            continue;
        }
        let Ok(signal) = f[2].trim().parse::<u8>() else {
            continue;
        };
        let security = f[3].trim();
        let ap = WifiAp {
            saved: saved.contains(&ssid),
            ssid,
            signal: signal.min(100),
            secured: !security.is_empty() && security != "--",
            in_use: f[0].trim() == "*",
        };
        match out.iter_mut().find(|o| o.ssid == ap.ssid) {
            Some(o) => {
                o.in_use |= ap.in_use;
                if ap.signal > o.signal {
                    o.signal = ap.signal;
                    o.secured = ap.secured;
                }
            }
            None => out.push(ap),
        }
    }
    out.sort_by(|a, b| {
        b.in_use
            .cmp(&a.in_use)
            .then(b.signal.cmp(&a.signal))
            .then(a.ssid.cmp(&b.ssid))
    });
    out
}

pub fn parse_saved_wifi(output: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in output.lines() {
        let f = split_fields(line);
        if f.get(1).map(String::as_str) == Some("802-11-wireless")
            && let Some(n) = f.first().filter(|n| !n.is_empty())
            && !out.contains(n)
        {
            out.push(n.clone());
        }
    }
    out
}

pub fn parse_devices(output: &str) -> Vec<IfaceInfo> {
    let mut out = Vec::new();
    for line in output.lines() {
        let f = split_fields(line);
        if f.len() < 3 {
            continue;
        }
        let kind = match f[1].as_str() {
            "ethernet" => Kind::Ethernet,
            "wifi" => Kind::Wifi,
            _ => continue,
        };
        let mut i = IfaceInfo::blank(&f[0], kind);
        i.state = f[2].clone();
        i.connected = f[2].starts_with("connected");
        i.profile = f.get(3).filter(|p| !p.is_empty() && *p != "--").cloned();
        out.push(i);
    }
    out
}

fn v4_cidr(value: &str) -> Option<(Ipv4Addr, u8)> {
    let (a, p) = value.split_once('/')?;
    Some((a.parse().ok()?, p.parse().ok()?))
}

pub fn apply_device_show(info: &mut IfaceInfo, output: &str) {
    for line in output.lines() {
        let f = split_fields(line);
        let Some(key) = f.first() else { continue };
        let value = f[1..].join(":");
        let key = key.split('[').next().unwrap_or(key);
        match key {
            "GENERAL.HWADDR" => info.mac = value,
            "IP4.ADDRESS" if info.addr.is_none() => info.addr = v4_cidr(&value),
            "IP4.GATEWAY" => info.gateway = value.parse().ok(),
            "IP4.DNS" => {
                if let Ok(d) = value.parse() {
                    info.dns.push(d);
                }
            }
            "GENERAL.CONNECTION"
                if info.profile.is_none() && value != "--" && !value.is_empty() =>
            {
                info.profile = Some(value)
            }
            _ => {}
        }
    }
}

pub fn parse_speed(text: &str) -> Option<u32> {
    let n: i64 = text.trim().parse().ok()?;
    (n > 0).then_some(n as u32)
}

pub fn parse_proc_wireless(text: &str, device: &str) -> Option<i32> {
    for line in text.lines().skip(2) {
        let (name, rest) = line.split_once(':')?;
        if name.trim() != device {
            continue;
        }
        let level = rest.split_whitespace().nth(2)?;
        let level = level.trim_end_matches('.');
        let n: f64 = level.parse().ok()?;
        let dbm = if n > 0.0 { n - 256.0 } else { n };
        return Some(dbm as i32);
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tcp {
    Open,
    Refused,
    TimedOut,
    Unreachable,
}

impl Tcp {
    pub fn answered(self) -> bool {
        matches!(self, Tcp::Open | Tcp::Refused)
    }
}

pub const PROBE_PORT: u16 = 53;
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

impl Check {
    pub fn new(label: &str, ok: bool, detail: impl Into<String>) -> Check {
        Check {
            label: label.into(),
            ok,
            detail: detail.into(),
        }
    }
}

pub fn run_checks(
    state: &NetworkState,
    snap: &NetSnapshot,
    mut tcp: impl FnMut(Ipv4Addr) -> Tcp,
) -> Vec<Check> {
    let mut out = Vec::new();
    let live = state.ifaces.iter().any(|i| i.carrier && i.up);
    out.push(match state.status() {
        NetworkStatus::Down(crate::network::NoNetwork::NoAdapter) => {
            Check::new("Link", false, "No network adapter")
        }
        NetworkStatus::Down(crate::network::NoNetwork::CableUnplugged) => {
            Check::new("Link", false, "Cable unplugged")
        }
        NetworkStatus::Down(crate::network::NoNetwork::WifiNotConnected) => {
            Check::new("Link", false, "Wi-Fi not connected")
        }
        _ if live => Check::new("Link", true, "Up"),
        _ => Check::new("Link", false, "Down"),
    });
    if !live {
        return out;
    }
    let Some(i) = snap.active() else {
        let addr = state.addresses.first();
        out.push(match addr {
            Some(a) => Check::new("Address", true, a.to_string()),
            None => Check::new("Address", false, "Waiting for an address"),
        });
        return out;
    };
    let Some((addr, _)) = i.addr else {
        out.push(Check::new("Address", false, "Waiting for an address"));
        return out;
    };
    out.push(Check::new("Address", true, addr.to_string()));
    match i.gateway {
        None => out.push(Check::new("Router", false, "No router address")),
        Some(g) => {
            let r = tcp(g);
            out.push(Check::new(
                "Router",
                r.answered(),
                if r.answered() {
                    format!("{g} answered")
                } else {
                    format!("{g} did not answer")
                },
            ));
        }
    }
    match i.dns.first() {
        None => out.push(Check::new("Name server", false, "No name server set")),
        Some(d) => {
            let r = tcp(*d);
            out.push(Check::new(
                "Name server",
                r.answered(),
                if r.answered() {
                    format!("{d} answered")
                } else {
                    format!("{d} did not answer")
                },
            ));
        }
    }
    out
}

pub fn internet_line(checks: &[Check]) -> Option<String> {
    let router = checks.iter().find(|c| c.label == "Router")?;
    let dns = checks.iter().find(|c| c.label == "Name server")?;
    if router.ok && dns.ok {
        Some("Router and name server answered".into())
    } else {
        None
    }
}

pub trait NetBackend: Send + Sync {
    fn snapshot(&self) -> Result<NetSnapshot, String>;
    fn scan(&self) -> Result<Vec<WifiAp>, String>;
    fn send(&self, req: &Request, secret: Option<&str>) -> Result<u64, String>;
    fn poll(&self) -> Vec<Reply>;
    fn tcp(&self, addr: Ipv4Addr) -> Tcp;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::IfaceState;

    const PI_ETH_UP: &str = "end0:ethernet:connected:Wired connection 1\nwlan0:wifi:disconnected:\np2p-dev-wlan0:wifi-p2p:disconnected:\nlo:loopback:connected (externally):lo\n";
    const PI_WIFI_UP: &str = "end0:ethernet:unavailable:\nwlan0:wifi:connected:Hollow Oak 5G\nlo:loopback:connected (externally):lo\n";
    const PI_BOTH: &str =
        "end0:ethernet:connected:Wired connection 1\nwlan0:wifi:connected:Hollow Oak 5G\n";
    const NONE: &str = "end0:ethernet:unavailable:\nwlan0:wifi:unavailable:\n";

    const SHOW_ETH: &str = "GENERAL.HWADDR:2C\\:CF\\:67\\:AA\\:BB\\:CC\nGENERAL.CONNECTION:Wired connection 1\nIP4.ADDRESS[1]:192.168.1.20/24\nIP4.GATEWAY:192.168.1.1\nIP4.DNS[1]:192.168.1.1\nIP4.DNS[2]:9.9.9.9\nIP6.ADDRESS[1]:fe80::1/64\n";

    fn info(output: &str, name: &str) -> IfaceInfo {
        parse_devices(output)
            .into_iter()
            .find(|i| i.name == name)
            .unwrap()
    }

    #[test]
    fn device_lists_from_a_pi_are_read_for_every_case() {
        let names = |t: &str| {
            parse_devices(t)
                .iter()
                .map(|i| (i.name.clone(), i.kind, i.connected))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(PI_ETH_UP),
            [
                ("end0".into(), Kind::Ethernet, true),
                ("wlan0".into(), Kind::Wifi, false)
            ]
        );
        assert_eq!(
            names(PI_WIFI_UP),
            [
                ("end0".into(), Kind::Ethernet, false),
                ("wlan0".into(), Kind::Wifi, true)
            ]
        );
        assert_eq!(names(PI_BOTH).iter().filter(|n| n.2).count(), 2);
        assert_eq!(names(NONE).iter().filter(|n| n.2).count(), 0);
        assert_eq!(
            info(PI_WIFI_UP, "wlan0").profile.as_deref(),
            Some("Hollow Oak 5G")
        );
        assert_eq!(info(PI_ETH_UP, "wlan0").profile, None);
    }

    #[test]
    fn device_show_gives_address_gateway_dns_and_mac() {
        let mut i = info(PI_ETH_UP, "end0");
        apply_device_show(&mut i, SHOW_ETH);
        assert_eq!(i.addr, Some((Ipv4Addr::new(192, 168, 1, 20), 24)));
        assert_eq!(i.gateway, Some(Ipv4Addr::new(192, 168, 1, 1)));
        assert_eq!(i.dns.len(), 2);
        assert_eq!(i.mac, "2C:CF:67:AA:BB:CC");
        assert_eq!(i.address_text(), "192.168.1.20/24");
    }

    #[test]
    fn wifi_scan_handles_hidden_colon_space_and_duplicates() {
        let saved = vec!["Hollow Oak 5G".to_string()];
        let out = "*:Hollow Oak 5G:82:WPA2\n :Cafe\\: Guest:58:\n : :60:WPA2\n ::40:WPA2\n :Hollow Oak 5G:70:WPA2\n :PrintBox 2C71:33:WPA1 WPA2\n :Weak:xx:WPA2\n :Open One:90:--\n";
        let list = parse_wifi_list(out, &saved);
        let names: Vec<_> = list.iter().map(|a| a.ssid.as_str()).collect();
        assert_eq!(
            names,
            ["Hollow Oak 5G", "Open One", "Cafe: Guest", "PrintBox 2C71"]
        );
        assert!(list[0].in_use && list[0].saved && list[0].secured);
        assert!(!list[1].secured);
        assert_eq!(list[0].signal, 82);
        assert!(!list[2].saved);
    }

    #[test]
    fn signal_levels_come_from_proc_wireless() {
        let t = "Inter-| sta-|   Quality        |   Discarded packets               | Missed | WE\n face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22\n wlan0: 0000   58.  -52.  -256        0      0      0      0      0        0\n";
        assert_eq!(parse_proc_wireless(t, "wlan0"), Some(-52));
        assert_eq!(parse_proc_wireless(t, "wlan1"), None);
        let old = " wlan0: 0000   58.  204.  -256        0      0      0      0      0        0\n";
        assert_eq!(
            parse_proc_wireless(&format!("a\nb\n{old}"), "wlan0"),
            Some(-52)
        );
    }

    #[test]
    fn speed_files_with_minus_one_are_none() {
        assert_eq!(parse_speed("1000\n"), Some(1000));
        assert_eq!(parse_speed("-1\n"), None);
        assert_eq!(parse_speed("x"), None);
    }

    #[test]
    fn saved_wifi_names_keep_colons_and_skip_other_types() {
        let t = "Wired connection 1:802-3-ethernet\nHollow Oak 5G:802-11-wireless\nCafe\\: Guest:802-11-wireless\nlo:loopback\n";
        assert_eq!(parse_saved_wifi(t), ["Hollow Oak 5G", "Cafe: Guest"]);
    }

    fn live(name: &str, wireless: bool) -> NetworkState {
        NetworkState {
            ifaces: vec![IfaceState {
                name: name.into(),
                carrier: true,
                up: true,
                wireless,
            }],
            addresses: vec![Ipv4Addr::new(192, 168, 1, 20)],
            default_via: vec![name.into()],
        }
    }

    #[test]
    fn the_summary_line_says_how_the_box_is_connected() {
        assert_eq!(
            summary(&NetworkState::up(), None),
            "Connected by cable, 192.168.1.20"
        );
        assert_eq!(
            summary(&NetworkState::unplugged(), None),
            "No network: cable unplugged"
        );
        let mut snap = NetSnapshot::default();
        let mut w = info(PI_WIFI_UP, "wlan0");
        apply_device_show(&mut w, "IP4.ADDRESS[1]:192.168.1.31/24\n");
        w.ssid = Some("Hollow Oak 5G".into());
        snap.ifaces.push(w);
        assert_eq!(
            summary(&live("wlan0", true), Some(&snap)),
            "Connected to Hollow Oak 5G, 192.168.1.31"
        );
        assert_eq!(
            summary(&live("wlan0", true), None),
            "Connected by Wi-Fi, 192.168.1.20"
        );
        let mut down = live("wlan0", true);
        down.ifaces[0].carrier = false;
        assert_eq!(summary(&down, None), "No network: wi-fi not connected");
        assert_eq!(
            summary(&NetworkState::default(), None),
            "No network: no network adapter"
        );
    }

    fn snap_with_gateway() -> NetSnapshot {
        let mut e = info(PI_ETH_UP, "end0");
        apply_device_show(&mut e, SHOW_ETH);
        NetSnapshot {
            ifaces: vec![e],
            hostname: "tvbench".into(),
            saved: vec![],
        }
    }

    #[test]
    fn checks_stop_at_the_first_broken_step() {
        let snap = snap_with_gateway();
        let all = run_checks(&NetworkState::up(), &snap, |_| Tcp::Refused);
        let labels: Vec<_> = all.iter().map(|c| (c.label.as_str(), c.ok)).collect();
        assert_eq!(
            labels,
            [
                ("Link", true),
                ("Address", true),
                ("Router", true),
                ("Name server", true)
            ]
        );
        assert!(internet_line(&all).is_some());

        let cut = run_checks(&NetworkState::unplugged(), &snap, |_| Tcp::Open);
        assert_eq!(cut.len(), 1);
        assert_eq!(cut[0].detail, "Cable unplugged");

        let dead = run_checks(&NetworkState::up(), &snap, |_| Tcp::TimedOut);
        assert!(!dead[2].ok && !dead[3].ok);
        assert!(internet_line(&dead).is_none());

        let mut lost = NetworkState::up();
        lost.addresses.clear();
        let none = run_checks(&lost, &NetSnapshot::default(), |_| Tcp::Open);
        assert_eq!(none[1].detail, "Waiting for an address");
    }

    #[test]
    fn checks_only_probe_the_router_and_its_resolver() {
        let snap = snap_with_gateway();
        let mut asked = Vec::new();
        run_checks(&NetworkState::up(), &snap, |a| {
            asked.push(a);
            Tcp::Open
        });
        assert_eq!(
            asked,
            [Ipv4Addr::new(192, 168, 1, 1), Ipv4Addr::new(192, 168, 1, 1)]
        );
    }

    #[test]
    fn link_text_covers_the_states() {
        let mut e = IfaceInfo::blank("end0", Kind::Ethernet);
        assert_eq!(e.link_text(), "Cable unplugged");
        e.link = true;
        e.connected = true;
        e.speed_mbps = Some(1000);
        assert_eq!(e.link_text(), "Connected, 1000 Mb/s");
        let mut w = IfaceInfo::blank("wlan0", Kind::Wifi);
        assert_eq!(w.link_text(), "Not connected");
        w.connected = true;
        w.ssid = Some("Oak".into());
        w.signal_pct = Some(80);
        w.signal_dbm = Some(-60);
        assert_eq!(w.link_text(), "Oak, -60 dBm, 80%");
    }
}
