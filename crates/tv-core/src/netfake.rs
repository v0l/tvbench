use std::net::Ipv4Addr;
use std::sync::Mutex;
use std::time::Duration;

use crate::netctl::{Event, Reply, Request};
use crate::netengine::fake::FakeNmcli;
use crate::netengine::{Engine, Ipv4Settings};
use crate::netstatus::{
    IfaceInfo, Kind, NetBackend, NetSnapshot, Tcp, WifiAp, apply_device_show, parse_devices,
};

struct Inner {
    engine: Engine<FakeNmcli>,
    now: Duration,
    next_id: u64,
    replies: Vec<Reply>,
    base: NetSnapshot,
    aps: Vec<WifiAp>,
    password: String,
    joined: Option<String>,
    hostname: String,
    scans: usize,
    sent: Vec<Request>,
    tcp_answers: bool,
    snapshot_error: Option<String>,
    scan_error: Option<String>,
}

pub struct FakeBackend {
    inner: Mutex<Inner>,
}

fn ap(ssid: &str, signal: u8, secured: bool, saved: bool) -> WifiAp {
    WifiAp {
        ssid: ssid.into(),
        signal,
        secured,
        in_use: false,
        saved,
    }
}

impl FakeBackend {
    pub fn pi() -> FakeBackend {
        let mut eth = parse_devices("end0:ethernet:connected:Wired connection 1\n").remove(0);
        apply_device_show(
            &mut eth,
            "GENERAL.HWADDR:2C\\:CF\\:67\\:AA\\:BB\\:CC\nIP4.ADDRESS[1]:192.168.1.20/24\nIP4.GATEWAY:192.168.1.1\nIP4.DNS[1]:192.168.1.1\nIP4.DNS[2]:9.9.9.9\n",
        );
        eth.link = true;
        eth.speed_mbps = Some(1000);
        let mut wifi = IfaceInfo::blank("wlan0", Kind::Wifi);
        wifi.state = "disconnected".into();
        wifi.mac = "2C:CF:67:11:22:33".into();
        let base = NetSnapshot {
            ifaces: vec![eth, wifi],
            hostname: "tvbench".into(),
            saved: vec!["Hollow Oak".into()],
        };
        FakeBackend {
            inner: Mutex::new(Inner {
                engine: Engine::new(FakeNmcli::new()),
                now: Duration::ZERO,
                next_id: 1,
                replies: Vec::new(),
                base,
                aps: vec![
                    ap("Hollow Oak 5G", 82, true, false),
                    ap("Hollow Oak", 74, true, true),
                    ap("Cafe Guest", 58, false, false),
                    ap("PrintBox 2C71", 33, true, false),
                ],
                password: "hunter2".into(),
                joined: None,
                hostname: "tvbench".into(),
                scans: 0,
                sent: Vec::new(),
                tcp_answers: true,
                snapshot_error: None,
                scan_error: None,
            }),
        }
    }

    pub fn wifi_only() -> FakeBackend {
        let b = FakeBackend::pi();
        {
            let mut i = b.inner.lock().unwrap();
            let eth = &mut i.base.ifaces[0];
            eth.connected = false;
            eth.link = false;
            eth.addr = None;
            eth.gateway = None;
            eth.dns.clear();
            eth.speed_mbps = None;
            eth.state = "unavailable".into();
            i.engine.nmcli_mut().active.clear();
        }
        b
    }

    pub fn advance(&self, by: Duration) {
        let mut i = self.inner.lock().unwrap();
        i.now += by;
        let now = i.now;
        if let Some(r) = i.engine.tick(now) {
            i.replies.push(r);
        }
    }

    pub fn sent(&self) -> Vec<Request> {
        self.inner.lock().unwrap().sent.clone()
    }

    pub fn scans(&self) -> usize {
        self.inner.lock().unwrap().scans
    }

    pub fn nmcli_calls(&self) -> Vec<Vec<String>> {
        self.inner.lock().unwrap().engine.nmcli().mutating()
    }

    pub fn ipv4(&self) -> Ipv4Settings {
        self.inner.lock().unwrap().engine.nmcli().ipv4.clone()
    }

    pub fn set_tcp_answers(&self, on: bool) {
        self.inner.lock().unwrap().tcp_answers = on;
    }

    pub fn set_unplugged(&self) {
        let mut i = self.inner.lock().unwrap();
        let eth = &mut i.base.ifaces[0];
        eth.connected = false;
        eth.link = false;
        eth.addr = None;
        eth.gateway = None;
        eth.dns.clear();
    }

    pub fn fail_snapshot(&self, why: &str) {
        self.inner.lock().unwrap().snapshot_error = Some(why.into());
    }

    pub fn fail_scan(&self, why: &str) {
        self.inner.lock().unwrap().scan_error = Some(why.into());
    }

    pub fn pending(&self) -> bool {
        self.inner.lock().unwrap().engine.pending().is_some()
    }
}

impl NetBackend for FakeBackend {
    fn snapshot(&self) -> Result<NetSnapshot, String> {
        let i = self.inner.lock().unwrap();
        if let Some(e) = &i.snapshot_error {
            return Err(e.clone());
        }
        let mut s = i.base.clone();
        s.hostname = i.hostname.clone();
        s.saved = i
            .engine
            .nmcli()
            .profiles
            .iter()
            .filter(|(_, t)| t == "802-11-wireless")
            .map(|(n, _)| n.clone())
            .collect();
        let manual = i.engine.nmcli().ipv4.clone();
        if manual.method == "manual"
            && let Some(eth) = s
                .ifaces
                .iter_mut()
                .find(|x| x.kind == Kind::Ethernet && x.connected)
            && let Some((a, p)) = manual.addresses.split_once('/')
        {
            eth.addr = Some((
                a.parse().unwrap_or(Ipv4Addr::UNSPECIFIED),
                p.parse().unwrap_or(24),
            ));
            eth.gateway = manual.gateway.parse().ok();
            eth.dns = manual
                .dns
                .split(',')
                .filter_map(|d| d.parse().ok())
                .collect();
        }
        if let Some(ssid) = &i.joined
            && let Some(w) = s.ifaces.iter_mut().find(|x| x.kind == Kind::Wifi)
        {
            w.connected = true;
            w.link = true;
            w.ssid = Some(ssid.clone());
            w.signal_pct = Some(80);
            w.signal_dbm = Some(-55);
            w.addr = Some((Ipv4Addr::new(192, 168, 1, 31), 24));
            w.gateway = Some(Ipv4Addr::new(192, 168, 1, 1));
            w.dns = vec![Ipv4Addr::new(192, 168, 1, 1)];
        }
        Ok(s)
    }

    fn scan(&self) -> Result<Vec<WifiAp>, String> {
        let mut i = self.inner.lock().unwrap();
        i.scans += 1;
        if let Some(e) = &i.scan_error {
            return Err(e.clone());
        }
        let saved: Vec<String> = i
            .engine
            .nmcli()
            .profiles
            .iter()
            .map(|(n, _)| n.clone())
            .collect();
        let joined = i.joined.clone();
        let mut out: Vec<WifiAp> = i
            .aps
            .iter()
            .map(|a| WifiAp {
                saved: saved.contains(&a.ssid),
                in_use: joined.as_deref() == Some(a.ssid.as_str()),
                ..a.clone()
            })
            .collect();
        out.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
        Ok(out)
    }

    fn send(&self, req: &Request, secret: Option<&str>) -> Result<u64, String> {
        let mut i = self.inner.lock().unwrap();
        let id = i.next_id;
        i.next_id += 1;
        i.sent.push(req.clone());
        let now = i.now;
        if let Request::WifiConnect { ssid, hidden } = req {
            let known = i.aps.iter().find(|a| &a.ssid == ssid).cloned();
            let saved = i
                .engine
                .nmcli()
                .profiles
                .iter()
                .any(|(n, t)| n == ssid && t == "802-11-wireless");
            let in_range = known.is_some() || *hidden;
            let needs =
                known.as_ref().map(|a| a.secured).unwrap_or(false) || (*hidden && secret.is_some());
            let good = secret == Some(i.password.as_str());
            let fail = if !in_range {
                Some("Error: No network with SSID 'x' found.")
            } else if needs && !good && (!saved || secret.is_some()) {
                Some(
                    "Error: Connection activation failed: Secrets were required, but not provided.",
                )
            } else {
                None
            };
            i.engine.nmcli_mut().fail_connect = fail.map(str::to_string);
        }
        let reply = i.engine.handle(now, id, req, secret);
        match (&reply.event, req) {
            (Event::Done, Request::WifiConnect { ssid, .. }) => i.joined = Some(ssid.clone()),
            (Event::Done, Request::WifiDisconnect) => i.joined = None,
            (Event::Done, Request::WifiForget(n)) if i.joined.as_deref() == Some(n.as_str()) => {
                i.joined = None
            }
            (Event::Done, Request::SetHostname(h)) => i.hostname = h.clone(),
            _ => {}
        }
        i.replies.push(reply);
        Ok(id)
    }

    fn poll(&self) -> Vec<Reply> {
        std::mem::take(&mut self.inner.lock().unwrap().replies)
    }

    fn tcp(&self, _addr: Ipv4Addr) -> Tcp {
        if self.inner.lock().unwrap().tcp_answers {
            Tcp::Open
        } else {
            Tcp::TimedOut
        }
    }
}
