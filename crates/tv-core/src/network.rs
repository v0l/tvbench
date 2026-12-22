use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::provider::ProviderError;

pub const POLL_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IfaceState {
    pub name: String,
    pub carrier: bool,
    pub up: bool,
    pub wireless: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkState {
    pub ifaces: Vec<IfaceState>,
    pub addresses: Vec<Ipv4Addr>,
    pub default_via: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoNetwork {
    NoAdapter,
    CableUnplugged,
    WifiNotConnected,
    WaitingForAddress,
    WaitingForRoute,
}

impl NoNetwork {
    pub fn detail(self) -> &'static str {
        match self {
            NoNetwork::NoAdapter => "No network adapter",
            NoNetwork::CableUnplugged => "Cable unplugged",
            NoNetwork::WifiNotConnected => "Wi-Fi not connected",
            NoNetwork::WaitingForAddress => "Waiting for an address",
            NoNetwork::WaitingForRoute => "Waiting for the router",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkStatus {
    Up,
    Down(NoNetwork),
}

impl NetworkStatus {
    pub fn is_up(self) -> bool {
        self == NetworkStatus::Up
    }
}

impl NetworkState {
    pub fn up() -> NetworkState {
        NetworkState {
            ifaces: vec![IfaceState {
                name: "eth0".into(),
                carrier: true,
                up: true,
                wireless: false,
            }],
            addresses: vec![Ipv4Addr::new(192, 168, 1, 20)],
            default_via: vec!["eth0".into()],
        }
    }

    pub fn unplugged() -> NetworkState {
        let mut s = NetworkState::up();
        s.ifaces[0].carrier = false;
        s.ifaces[0].up = false;
        s.addresses.clear();
        s.default_via.clear();
        s
    }

    pub fn status(&self) -> NetworkStatus {
        let live: Vec<&IfaceState> = self.ifaces.iter().filter(|i| i.carrier && i.up).collect();
        if live.is_empty() {
            let reason = if self.ifaces.iter().any(|i| !i.wireless) {
                NoNetwork::CableUnplugged
            } else if self.ifaces.is_empty() {
                NoNetwork::NoAdapter
            } else {
                NoNetwork::WifiNotConnected
            };
            return NetworkStatus::Down(reason);
        }
        if self.addresses.is_empty() {
            return NetworkStatus::Down(NoNetwork::WaitingForAddress);
        }
        if !live.iter().any(|i| self.default_via.contains(&i.name)) {
            return NetworkStatus::Down(NoNetwork::WaitingForRoute);
        }
        NetworkStatus::Up
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    NameNotFound,
    Refused,
    TimedOut,
    NoAnswer,
}

impl Reach {
    pub fn detail(self) -> &'static str {
        match self {
            Reach::NameNotFound => "name not found",
            Reach::Refused => "connection refused",
            Reach::TimedOut => "timed out",
            Reach::NoAnswer => "no answer",
        }
    }

    pub fn of(e: &ProviderError) -> Option<Reach> {
        match e {
            ProviderError::NameNotFound => Some(Reach::NameNotFound),
            ProviderError::Refused => Some(Reach::Refused),
            ProviderError::Timeout => Some(Reach::TimedOut),
            ProviderError::Offline => Some(Reach::NoAnswer),
            _ => None,
        }
    }
}

pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let rest = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let rest = rest.rsplit('@').next().unwrap_or(rest);
    rest.to_string()
}

pub fn network_failure_text(net: NetworkStatus, e: &ProviderError, host: Option<&str>) -> String {
    if let NetworkStatus::Down(why) = net {
        return format!("No network, {}", why.detail().to_lowercase());
    }
    if matches!(e, ProviderError::Unauthorised) {
        return "Signed out".into();
    }
    match Reach::of(e) {
        Some(r) => match host {
            Some(h) => format!("Cannot reach {h}, {}", r.detail()),
            None => format!("Cannot reach the server, {}", r.detail()),
        },
        None => crate::redact::hide_urls(&e.to_string()),
    }
}

pub trait NetworkProbe: Send {
    fn read(&mut self) -> NetworkState;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub was: NetworkState,
    pub now: NetworkState,
}

impl Change {
    pub fn gained_network(&self) -> bool {
        !self.was.status().is_up() && self.now.status().is_up()
    }

    pub fn lost_network(&self) -> bool {
        self.was.status().is_up() && !self.now.status().is_up()
    }
}

pub struct NetworkMonitor {
    probe: Box<dyn NetworkProbe>,
    state: Option<NetworkState>,
    last_read: Option<Duration>,
    interval: Duration,
}

impl NetworkMonitor {
    pub fn new(probe: Box<dyn NetworkProbe>) -> NetworkMonitor {
        NetworkMonitor {
            probe,
            state: None,
            last_read: None,
            interval: POLL_INTERVAL,
        }
    }

    pub fn always_up() -> NetworkMonitor {
        NetworkMonitor::new(Box::new(SharedProbe::new(NetworkState::up())))
    }

    pub fn state(&self) -> NetworkState {
        self.state.clone().unwrap_or_else(NetworkState::up)
    }

    pub fn status(&self) -> NetworkStatus {
        self.state
            .as_ref()
            .map(|s| s.status())
            .unwrap_or(NetworkStatus::Up)
    }

    pub fn poll(&mut self, now: Duration) -> Option<Change> {
        if let Some(last) = self.last_read
            && now < last + self.interval
        {
            return None;
        }
        self.last_read = Some(now);
        let read = self.probe.read();
        match self.state.replace(read.clone()) {
            Some(was) if was != read => {
                log::info!("network {:?} became {:?}", was.status(), read.status());
                log::debug!("network detail {read:?}");
                Some(Change { was, now: read })
            }
            None => {
                log::info!("network {:?}", read.status());
                None
            }
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct SharedProbe {
    state: Arc<Mutex<NetworkState>>,
    reads: Arc<AtomicUsize>,
}

impl SharedProbe {
    pub fn new(state: NetworkState) -> SharedProbe {
        SharedProbe {
            state: Arc::new(Mutex::new(state)),
            reads: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn set(&self, state: NetworkState) {
        *self.state.lock().unwrap() = state;
    }

    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl NetworkProbe for SharedProbe {
    fn read(&mut self) -> NetworkState {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.state.lock().unwrap().clone()
    }
}

pub struct LinuxProbe {
    sys: PathBuf,
    proc: PathBuf,
}

impl LinuxProbe {
    pub fn system() -> LinuxProbe {
        LinuxProbe::at("/sys", "/proc")
    }

    pub fn at(sys: impl Into<PathBuf>, proc: impl Into<PathBuf>) -> LinuxProbe {
        LinuxProbe {
            sys: sys.into(),
            proc: proc.into(),
        }
    }
}

fn skipped(name: &str) -> bool {
    name == "lo"
        || ["docker", "veth", "br-", "virbr", "tun", "tap"]
            .iter()
            .any(|p| name.starts_with(p))
}

fn read_trim(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

fn read_ifaces(sys: &Path) -> Vec<IfaceState> {
    let dir = sys.join("class/net");
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if skipped(&name) {
            continue;
        }
        let p = e.path();
        let carrier = read_trim(&p.join("carrier")).as_deref() == Some("1");
        let up = matches!(
            read_trim(&p.join("operstate")).as_deref(),
            Some("up") | Some("unknown")
        );
        out.push(IfaceState {
            wireless: p.join("wireless").exists(),
            name,
            carrier,
            up,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn parse_fib_trie(text: &str) -> Vec<Ipv4Addr> {
    let mut found = BTreeSet::new();
    let mut last: Option<Ipv4Addr> = None;
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("|--") {
            last = rest.trim().parse().ok();
        } else if t.starts_with("/32 host LOCAL")
            && let Some(a) = last
            && !a.is_loopback()
            && !a.is_link_local()
        {
            found.insert(a);
        }
    }
    found.into_iter().collect()
}

pub fn parse_default_routes(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 || f[1] != "00000000" {
            continue;
        }
        let flags = u32::from_str_radix(f[3], 16).unwrap_or(0);
        if flags & 0x3 == 0x3 {
            out.push(f[0].to_string());
        }
    }
    out.sort();
    out.dedup();
    out
}

impl NetworkProbe for LinuxProbe {
    fn read(&mut self) -> NetworkState {
        let fib = std::fs::read_to_string(self.proc.join("net/fib_trie")).unwrap_or_default();
        let route = std::fs::read_to_string(self.proc.join("net/route")).unwrap_or_default();
        NetworkState {
            ifaces: read_ifaces(&self.sys),
            addresses: parse_fib_trie(&fib),
            default_via: parse_default_routes(&route),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    fn monitor(state: NetworkState) -> (NetworkMonitor, SharedProbe) {
        let probe = SharedProbe::new(state);
        (NetworkMonitor::new(Box::new(probe.clone())), probe)
    }

    fn unplugged() -> NetworkState {
        let mut s = NetworkState::up();
        s.ifaces[0].carrier = false;
        s.ifaces[0].up = false;
        s.addresses.clear();
        s.default_via.clear();
        s
    }

    #[test]
    fn unplug_and_replug_are_two_changes() {
        let (mut m, p) = monitor(NetworkState::up());
        assert!(m.poll(at(0)).is_none());
        p.set(unplugged());
        let c = m.poll(at(1)).unwrap();
        assert!(c.lost_network());
        assert_eq!(m.status(), NetworkStatus::Down(NoNetwork::CableUnplugged));
        p.set(NetworkState::up());
        let c = m.poll(at(2)).unwrap();
        assert!(c.gained_network());
    }

    #[test]
    fn an_address_change_is_a_change() {
        let (mut m, p) = monitor(NetworkState::up());
        m.poll(at(0));
        let mut s = NetworkState::up();
        s.addresses = vec![Ipv4Addr::new(10, 0, 0, 7)];
        p.set(s);
        let c = m.poll(at(1)).unwrap();
        assert!(!c.gained_network() && !c.lost_network());
    }

    #[test]
    fn losing_the_default_route_is_down_and_gaining_it_is_up() {
        let (mut m, p) = monitor(NetworkState::up());
        m.poll(at(0));
        let mut s = NetworkState::up();
        s.default_via.clear();
        p.set(s);
        assert!(m.poll(at(1)).unwrap().lost_network());
        assert_eq!(m.status(), NetworkStatus::Down(NoNetwork::WaitingForRoute));
        p.set(NetworkState::up());
        assert!(m.poll(at(2)).unwrap().gained_network());
    }

    #[test]
    fn a_flap_inside_one_round_is_one_change_or_none() {
        let (mut m, p) = monitor(NetworkState::up());
        m.poll(at(0));
        p.set(unplugged());
        assert!(m.poll(Duration::from_millis(300)).is_none());
        p.set(NetworkState::up());
        assert!(m.poll(Duration::from_millis(600)).is_none());
        assert!(m.poll(at(1)).is_none());
        assert_eq!(p.reads(), 2);
    }

    #[test]
    fn an_adapter_that_appears_late_brings_the_network_up() {
        let (mut m, p) = monitor(NetworkState::default());
        m.poll(at(0));
        assert_eq!(m.status(), NetworkStatus::Down(NoNetwork::NoAdapter));
        p.set(NetworkState::up());
        assert!(m.poll(at(1)).unwrap().gained_network());
    }

    #[test]
    fn waiting_for_an_address_is_named() {
        let mut s = NetworkState::up();
        s.addresses.clear();
        assert_eq!(
            s.status(),
            NetworkStatus::Down(NoNetwork::WaitingForAddress)
        );
    }

    #[test]
    fn wifi_only_boxes_say_wifi() {
        let mut s = unplugged();
        s.ifaces[0].wireless = true;
        assert_eq!(s.status(), NetworkStatus::Down(NoNetwork::WifiNotConnected));
    }

    #[test]
    fn the_probe_reads_once_per_poll_interval() {
        let (mut m, p) = monitor(NetworkState::up());
        for ms in (0..5000).step_by(16) {
            m.poll(Duration::from_millis(ms));
        }
        assert_eq!(p.reads(), 5);
    }

    fn tree(carrier: &str, operstate: &str, fib: &str, route: &str) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for (name, c, o) in [
            ("eth0", carrier, operstate),
            ("lo", "1", "unknown"),
            ("docker0", "1", "up"),
            ("veth1", "1", "up"),
        ] {
            let p = d.path().join("sys/class/net").join(name);
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("carrier"), c).unwrap();
            std::fs::write(p.join("operstate"), o).unwrap();
        }
        let n = d.path().join("proc/net");
        std::fs::create_dir_all(&n).unwrap();
        std::fs::write(n.join("fib_trie"), fib).unwrap();
        std::fs::write(n.join("route"), route).unwrap();
        d
    }

    const FIB: &str = "Main:\n  +-- 0.0.0.0/0 3 0 5\n     |-- 0.0.0.0\n        /0 universe UNICAST\n     +-- 192.168.1.0/24 2 0 2\n        |-- 192.168.1.20\n           /32 host LOCAL\n        |-- 192.168.1.255\n           /32 link BROADCAST\n     +-- 127.0.0.0/8 2 0 2\n        |-- 127.0.0.1\n           /32 host LOCAL\n";
    const ROUTE: &str = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\neth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\neth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";

    #[test]
    fn the_linux_probe_reads_fake_sys_and_proc_trees() {
        let d = tree("1", "up", FIB, ROUTE);
        let mut p = LinuxProbe::at(d.path().join("sys"), d.path().join("proc"));
        let s = p.read();
        assert_eq!(s.ifaces.len(), 1);
        assert_eq!(s.addresses, vec![Ipv4Addr::new(192, 168, 1, 20)]);
        assert_eq!(s.default_via, vec!["eth0".to_string()]);
        assert_eq!(s.status(), NetworkStatus::Up);
    }

    #[test]
    fn the_reason_text_names_each_failure_kind() {
        let up = NetworkStatus::Up;
        let h = Some("jelly.lan:8096");
        assert_eq!(
            network_failure_text(up, &ProviderError::NameNotFound, h),
            "Cannot reach jelly.lan:8096, name not found"
        );
        assert_eq!(
            network_failure_text(up, &ProviderError::Refused, h),
            "Cannot reach jelly.lan:8096, connection refused"
        );
        assert_eq!(
            network_failure_text(up, &ProviderError::Timeout, h),
            "Cannot reach jelly.lan:8096, timed out"
        );
        assert_eq!(
            network_failure_text(up, &ProviderError::Unauthorised, h),
            "Signed out"
        );
        assert_eq!(
            network_failure_text(
                NetworkStatus::Down(NoNetwork::CableUnplugged),
                &ProviderError::Timeout,
                h
            ),
            "No network, cable unplugged"
        );
        assert_eq!(
            network_failure_text(
                NetworkStatus::Down(NoNetwork::WaitingForAddress),
                &ProviderError::Offline,
                None
            ),
            "No network, waiting for an address"
        );
    }

    #[test]
    fn the_host_is_taken_from_a_url_without_credentials() {
        assert_eq!(
            host_of("http://bob:pw@jelly.lan:8096/web?x=1"),
            "jelly.lan:8096"
        );
        assert_eq!(host_of("jelly.lan"), "jelly.lan");
    }

    #[test]
    fn the_linux_probe_sees_an_unplugged_cable() {
        let d = tree("0", "down", "", "Iface\tDestination\n");
        let mut p = LinuxProbe::at(d.path().join("sys"), d.path().join("proc"));
        assert_eq!(
            p.read().status(),
            NetworkStatus::Down(NoNetwork::CableUnplugged)
        );
    }
}
