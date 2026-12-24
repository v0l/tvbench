use std::time::Duration;

use crate::netctl::{Event, REVERT_AFTER, Reply, Request, StaticIp};

pub struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

pub trait Nmcli {
    fn run(&mut self, args: &[String]) -> Output;
    fn run_with_secret(&mut self, args: &[String], secret: &str) -> Output;
}

pub fn split_fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    fields.last_mut().unwrap().push(n);
                }
            }
            ':' => fields.push(String::new()),
            _ => fields.last_mut().unwrap().push(c),
        }
    }
    fields
}

pub fn explain_failure(stderr: &str) -> String {
    let low = stderr.to_lowercase();
    if low.contains("secrets were required")
        || low.contains("password")
        || low.contains("802-11-wireless-security")
    {
        "The password was not accepted".into()
    } else if low.contains("no network with ssid") {
        "That network is no longer in range".into()
    } else if low.contains("timeout") || low.contains("timed out") {
        "The network did not answer in time".into()
    } else {
        "The box could not join that network".into()
    }
}

const WIRED: &str = "802-3-ethernet";
const WIRELESS: &str = "802-11-wireless";

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

pub fn argv_radio_on() -> Vec<String> {
    args(&["radio", "wifi", "on"])
}

pub fn argv_rescan() -> Vec<String> {
    args(&["device", "wifi", "rescan"])
}

pub fn argv_connect_open(ssid: &str, hidden: bool) -> Vec<String> {
    let mut v = args(&["--wait", "30", "device", "wifi", "connect", ssid]);
    if hidden {
        v.push("hidden".into());
        v.push("yes".into());
    }
    v
}

pub fn argv_add_psk(ssid: &str, hidden: bool) -> Vec<String> {
    let mut v = args(&[
        "connection",
        "add",
        "type",
        "wifi",
        "con-name",
        ssid,
        "ssid",
        ssid,
        "wifi-sec.key-mgmt",
        "wpa-psk",
        "wifi-sec.psk-flags",
        "0",
    ]);
    if hidden {
        v.push("802-11-wireless.hidden".into());
        v.push("yes".into());
    }
    v
}

pub fn passwd_file_text(secret: &str) -> String {
    format!("wifi-sec.psk:{secret}\n")
}

pub fn argv_up(name: &str) -> Vec<String> {
    args(&["--wait", "30", "connection", "up", "id", name])
}

pub fn argv_delete(name: &str) -> Vec<String> {
    args(&["connection", "delete", "id", name])
}

pub fn argv_list_connections() -> Vec<String> {
    args(&["-t", "-f", "NAME,TYPE", "connection", "show"])
}

pub fn argv_list_active() -> Vec<String> {
    args(&[
        "-t",
        "-f",
        "NAME,TYPE,DEVICE",
        "connection",
        "show",
        "--active",
    ])
}

pub fn argv_list_devices() -> Vec<String> {
    args(&["-t", "-f", "DEVICE,TYPE,STATE", "device"])
}

pub fn argv_disconnect(device: &str) -> Vec<String> {
    args(&["device", "disconnect", device])
}

pub fn argv_hostname(name: &str) -> Vec<String> {
    args(&["general", "hostname", name])
}

pub fn argv_show_ipv4(name: &str) -> Vec<String> {
    args(&[
        "-t",
        "-f",
        "ipv4.method,ipv4.addresses,ipv4.gateway,ipv4.dns",
        "connection",
        "show",
        "id",
        name,
    ])
}

pub fn argv_modify(name: &str, snap: &Ipv4Settings) -> Vec<String> {
    let mut v = args(&["connection", "modify", "id", name]);
    for (k, val) in [
        ("ipv4.method", snap.method.as_str()),
        ("ipv4.addresses", snap.addresses.as_str()),
        ("ipv4.gateway", snap.gateway.as_str()),
        ("ipv4.dns", snap.dns.as_str()),
    ] {
        v.push(k.into());
        v.push(val.into());
    }
    v
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Ipv4Settings {
    pub method: String,
    pub addresses: String,
    pub gateway: String,
    pub dns: String,
}

impl Ipv4Settings {
    pub fn dhcp() -> Ipv4Settings {
        Ipv4Settings {
            method: "auto".into(),
            ..Ipv4Settings::default()
        }
    }

    pub fn manual(s: &StaticIp) -> Ipv4Settings {
        Ipv4Settings {
            method: "manual".into(),
            addresses: format!("{}/{}", s.addr, s.prefix),
            gateway: s.gateway.to_string(),
            dns: s
                .dns
                .iter()
                .map(|d| d.to_string())
                .collect::<Vec<_>>()
                .join(","),
        }
    }

    pub fn parse(text: &str) -> Option<Ipv4Settings> {
        let mut out = Ipv4Settings::default();
        let mut has_method = false;
        for line in text.lines() {
            let (key, rest) = line.split_once(':')?;
            let value = split_fields(&format!("x:{rest}")).split_off(1).join(":");
            let value = value.trim().to_string();
            let safe = value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".,/ -|".contains(c));
            if !safe {
                return None;
            }
            let value = if value == "--" { String::new() } else { value };
            match key {
                "ipv4.method" => {
                    out.method = value;
                    has_method = true;
                }
                "ipv4.addresses" => out.addresses = value,
                "ipv4.gateway" => out.gateway = value,
                "ipv4.dns" => out.dns = value,
                _ => {}
            }
        }
        (has_method && matches!(out.method.as_str(), "auto" | "manual")).then_some(out)
    }

    pub fn to_text(&self) -> String {
        format!(
            "method={}\naddresses={}\ngateway={}\ndns={}\n",
            self.method, self.addresses, self.gateway, self.dns
        )
    }

    pub fn from_text(text: &str) -> Option<Ipv4Settings> {
        let mut out = Ipv4Settings::default();
        for line in text.lines() {
            let (k, v) = line.split_once('=')?;
            match k {
                "method" => out.method = v.to_string(),
                "addresses" => out.addresses = v.to_string(),
                "gateway" => out.gateway = v.to_string(),
                "dns" => out.dns = v.to_string(),
                _ => {}
            }
        }
        matches!(out.method.as_str(), "auto" | "manual").then_some(out)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub id: u64,
    pub profile: String,
    pub previous: Ipv4Settings,
    pub deadline: Duration,
}

pub struct Engine<N: Nmcli> {
    nmcli: N,
    pending: Option<Pending>,
}

impl<N: Nmcli> Engine<N> {
    pub fn new(nmcli: N) -> Engine<N> {
        Engine {
            nmcli,
            pending: None,
        }
    }

    pub fn nmcli(&self) -> &N {
        &self.nmcli
    }

    pub fn nmcli_mut(&mut self) -> &mut N {
        &mut self.nmcli
    }

    pub fn pending(&self) -> Option<&Pending> {
        self.pending.as_ref()
    }

    pub fn pending_text(&self) -> Option<String> {
        self.pending.as_ref().map(|p| {
            format!(
                "id={}\nprofile={}\n{}",
                p.id,
                p.profile,
                p.previous.to_text()
            )
        })
    }

    pub fn recover(&mut self, text: &str) -> Option<Reply> {
        let mut lines = text.lines();
        let id: u64 = lines.next()?.strip_prefix("id=")?.parse().ok()?;
        let profile = lines.next()?.strip_prefix("profile=")?.to_string();
        let rest: Vec<&str> = lines.collect();
        let previous = Ipv4Settings::from_text(&rest.join("\n"))?;
        crate::netctl::valid_profile_name(&profile).ok()?;
        let pending = Pending {
            id,
            profile,
            previous,
            deadline: Duration::ZERO,
        };
        self.pending = Some(pending);
        self.tick(Duration::ZERO)
    }

    pub fn deadline(&self) -> Option<Duration> {
        self.pending.as_ref().map(|p| p.deadline)
    }

    pub fn tick(&mut self, now: Duration) -> Option<Reply> {
        let due = self.pending.as_ref().is_some_and(|p| now >= p.deadline);
        if !due {
            return None;
        }
        let p = self.pending.take()?;
        Some(self.restore(p))
    }

    fn restore(&mut self, p: Pending) -> Reply {
        let modify = self.nmcli.run(&argv_modify(&p.profile, &p.previous));
        let up = self.nmcli.run(&argv_up(&p.profile));
        if modify.ok && up.ok {
            Reply::new(p.id, Event::Reverted, "Went back to the previous settings")
        } else {
            Reply::new(
                p.id,
                Event::Failed,
                "Could not restore the previous settings",
            )
        }
    }

    pub fn handle(&mut self, now: Duration, id: u64, req: &Request, secret: Option<&str>) -> Reply {
        match req {
            Request::WifiRescan => self.rescan(id),
            Request::WifiConnect { ssid, hidden } => self.connect(id, ssid, *hidden, secret),
            Request::WifiForget(name) => self.forget(id, name),
            Request::WifiDisconnect => self.disconnect(id),
            Request::SetHostname(name) => {
                let out = self.nmcli.run(&argv_hostname(name));
                if out.ok {
                    Reply::new(id, Event::Done, "Name changed")
                } else {
                    Reply::new(id, Event::Failed, "The name could not be changed")
                }
            }
            Request::SetIpDhcp => self.set_ip(now, id, Ipv4Settings::dhcp()),
            Request::SetIpStatic(s) => self.set_ip(now, id, Ipv4Settings::manual(s)),
            Request::Confirm => match self.pending.take() {
                Some(p) => Reply::new(p.id, Event::Confirmed, "Settings kept"),
                None => Reply::new(id, Event::Failed, "Nothing to confirm"),
            },
            Request::Revert => match self.pending.take() {
                Some(p) => self.restore(p),
                None => Reply::new(id, Event::Failed, "Nothing to revert"),
            },
        }
    }

    fn profiles(&mut self) -> Vec<(String, String)> {
        let out = self.nmcli.run(&argv_list_connections());
        out.stdout
            .lines()
            .filter_map(|l| {
                let f = split_fields(l);
                Some((f.first()?.clone(), f.get(1)?.clone()))
            })
            .collect()
    }

    fn rescan(&mut self, id: u64) -> Reply {
        let radio = self.nmcli.run(&argv_radio_on());
        if !radio.ok {
            return Reply::new(id, Event::Failed, "Wi-Fi could not be turned on");
        }
        let out = self.nmcli.run(&argv_rescan());
        let scan_is_coming = out.stderr.contains("Scanning not allowed");
        if out.ok || scan_is_coming {
            Reply::new(id, Event::Done, "Scanning")
        } else {
            Reply::new(id, Event::Failed, "The Wi-Fi scan could not start")
        }
    }

    fn connect(&mut self, id: u64, ssid: &str, hidden: bool, secret: Option<&str>) -> Reply {
        let existed = self
            .profiles()
            .iter()
            .any(|(n, t)| n == ssid && t == WIRELESS);
        let out = match secret {
            Some(p) => {
                let added = if existed {
                    Output {
                        ok: true,
                        stdout: String::new(),
                        stderr: String::new(),
                    }
                } else {
                    self.nmcli.run(&argv_add_psk(ssid, hidden))
                };
                if added.ok {
                    self.nmcli
                        .run_with_secret(&argv_up(ssid), &passwd_file_text(p))
                } else {
                    added
                }
            }
            None if existed => self.nmcli.run(&argv_up(ssid)),
            None => self.nmcli.run(&argv_connect_open(ssid, hidden)),
        };
        if out.ok {
            return Reply::new(id, Event::Done, &format!("Connected to {ssid}"));
        }
        if !existed {
            self.nmcli.run(&argv_delete(ssid));
        }
        Reply::new(id, Event::Failed, &explain_failure(&out.stderr))
    }

    fn forget(&mut self, id: u64, name: &str) -> Reply {
        let is_wifi = self
            .profiles()
            .iter()
            .any(|(n, t)| n == name && t == WIRELESS);
        if !is_wifi {
            return Reply::new(id, Event::Failed, "That is not a saved Wi-Fi network");
        }
        let out = self.nmcli.run(&argv_delete(name));
        if out.ok {
            Reply::new(id, Event::Done, "Forgotten")
        } else {
            Reply::new(id, Event::Failed, "Could not forget that network")
        }
    }

    fn disconnect(&mut self, id: u64) -> Reply {
        let out = self.nmcli.run(&argv_list_devices());
        let device = out.stdout.lines().find_map(|l| {
            let f = split_fields(l);
            let wifi = f.get(1).map(String::as_str) == Some("wifi");
            let up = f.get(2).is_some_and(|s| s.starts_with("connected"));
            (wifi && up).then(|| f[0].clone())
        });
        let Some(device) = device.filter(|d| device_name_ok(d)) else {
            return Reply::new(id, Event::Failed, "Wi-Fi is not connected");
        };
        let out = self.nmcli.run(&argv_disconnect(&device));
        if out.ok {
            Reply::new(id, Event::Done, "Disconnected")
        } else {
            Reply::new(id, Event::Failed, "Could not disconnect")
        }
    }

    fn active_profile(&mut self) -> Option<String> {
        let out = self.nmcli.run(&argv_list_active());
        let rows: Vec<Vec<String>> = out.stdout.lines().map(split_fields).collect();
        for kind in [WIRED, WIRELESS] {
            if let Some(r) = rows
                .iter()
                .find(|r| r.get(1).map(String::as_str) == Some(kind))
            {
                return r.first().cloned().filter(|n| !n.is_empty());
            }
        }
        None
    }

    fn set_ip(&mut self, now: Duration, id: u64, wanted: Ipv4Settings) -> Reply {
        let Some(profile) = self.active_profile() else {
            return Reply::new(id, Event::Failed, "There is no active connection to change");
        };
        let previous = match &self.pending {
            Some(p) if p.profile == profile => p.previous.clone(),
            _ => {
                let shown = self.nmcli.run(&argv_show_ipv4(&profile));
                match Ipv4Settings::parse(&shown.stdout).filter(|_| shown.ok) {
                    Some(s) => s,
                    None => {
                        return Reply::new(
                            id,
                            Event::Failed,
                            "The current settings could not be read",
                        );
                    }
                }
            }
        };
        self.pending = None;
        let modify = self.nmcli.run(&argv_modify(&profile, &wanted));
        let up = if modify.ok {
            self.nmcli.run(&argv_up(&profile))
        } else {
            Output {
                ok: false,
                stdout: String::new(),
                stderr: String::new(),
            }
        };
        let pending = Pending {
            id,
            profile: profile.clone(),
            previous,
            deadline: now + REVERT_AFTER,
        };
        if !(modify.ok && up.ok) {
            self.restore(pending);
            return Reply::new(id, Event::Failed, "The settings could not be applied");
        }
        self.pending = Some(pending);
        let mut r = Reply::new(id, Event::Pending, "Keep these settings?");
        r.revert_secs = REVERT_AFTER.as_secs() as u32;
        r
    }
}

pub fn device_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 15
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

pub mod fake {
    use super::*;

    pub struct FakeNmcli {
        pub calls: Vec<Vec<String>>,
        pub secrets: Vec<String>,
        pub profiles: Vec<(String, String)>,
        pub active: Vec<(String, String, String)>,
        pub ipv4: Ipv4Settings,
        pub wifi_device_up: bool,
        pub fail_connect: Option<String>,
        pub fail_up_with_method: Option<String>,
    }

    impl Default for FakeNmcli {
        fn default() -> Self {
            FakeNmcli::new()
        }
    }

    impl FakeNmcli {
        pub fn new() -> FakeNmcli {
            FakeNmcli {
                calls: Vec::new(),
                secrets: Vec::new(),
                profiles: vec![
                    ("Wired connection 1".into(), WIRED.into()),
                    ("Hollow Oak".into(), WIRELESS.into()),
                ],
                active: vec![("Wired connection 1".into(), WIRED.into(), "end0".into())],
                ipv4: Ipv4Settings::dhcp(),
                wifi_device_up: true,
                fail_connect: None,
                fail_up_with_method: None,
            }
        }

        pub fn mutating(&self) -> Vec<Vec<String>> {
            self.calls
                .iter()
                .filter(|c| c.first().map(String::as_str) != Some("-t"))
                .cloned()
                .collect()
        }
    }

    fn out(ok: bool, stdout: &str, stderr: &str) -> Output {
        Output {
            ok,
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    impl Nmcli for FakeNmcli {
        fn run_with_secret(&mut self, a: &[String], secret: &str) -> Output {
            self.calls.push(a.to_vec());
            self.secrets.push(secret.to_string());
            match &self.fail_connect {
                Some(e) => out(false, "", e),
                None => out(true, "", ""),
            }
        }

        fn run(&mut self, a: &[String]) -> Output {
            self.calls.push(a.to_vec());
            let s: Vec<&str> = a.iter().map(String::as_str).collect();
            match s.as_slice() {
                ["-t", "-f", "NAME,TYPE", "connection", "show"] => out(
                    true,
                    &self
                        .profiles
                        .iter()
                        .map(|(n, t)| format!("{}:{t}\n", n.replace(':', "\\:")))
                        .collect::<String>(),
                    "",
                ),
                [
                    "-t",
                    "-f",
                    "NAME,TYPE,DEVICE",
                    "connection",
                    "show",
                    "--active",
                ] => out(
                    true,
                    &self
                        .active
                        .iter()
                        .map(|(n, t, d)| format!("{n}:{t}:{d}\n"))
                        .collect::<String>(),
                    "",
                ),
                ["-t", "-f", "DEVICE,TYPE,STATE", "device"] => out(
                    true,
                    &format!(
                        "end0:ethernet:connected\nwlan0:wifi:{}\nlo:loopback:unmanaged\n",
                        if self.wifi_device_up {
                            "connected"
                        } else {
                            "disconnected"
                        }
                    ),
                    "",
                ),
                ["-t", "-f", _, "connection", "show", "id", _] => out(
                    true,
                    &format!(
                        "ipv4.method:{}\nipv4.addresses:{}\nipv4.gateway:{}\nipv4.dns:{}\n",
                        self.ipv4.method,
                        or_dashes(&self.ipv4.addresses),
                        or_dashes(&self.ipv4.gateway),
                        or_dashes(&self.ipv4.dns)
                    ),
                    "",
                ),
                [
                    "connection",
                    "modify",
                    "id",
                    _,
                    "ipv4.method",
                    m,
                    "ipv4.addresses",
                    ad,
                    "ipv4.gateway",
                    g,
                    "ipv4.dns",
                    d,
                ] => {
                    self.ipv4 = Ipv4Settings {
                        method: m.to_string(),
                        addresses: ad.to_string(),
                        gateway: g.to_string(),
                        dns: d.to_string(),
                    };
                    out(true, "", "")
                }
                ["--wait", "30", "connection", "up", "id", _] => {
                    if self.fail_up_with_method.as_deref() == Some(self.ipv4.method.as_str()) {
                        out(false, "", "Error: Connection activation failed")
                    } else {
                        out(true, "", "")
                    }
                }
                ["connection", "add", "type", "wifi", "con-name", name, ..] => {
                    self.profiles.push((name.to_string(), WIRELESS.into()));
                    out(true, "", "")
                }
                ["--wait", "30", "device", "wifi", "connect", ssid, ..] => {
                    if let Some(e) = &self.fail_connect {
                        out(false, "", e)
                    } else {
                        if !self.profiles.iter().any(|(n, _)| n == ssid) {
                            self.profiles.push((ssid.to_string(), WIRELESS.into()));
                        }
                        out(true, "", "")
                    }
                }
                ["connection", "delete", "id", name] => {
                    self.profiles.retain(|(n, _)| n != name);
                    out(true, "", "")
                }
                _ => out(true, "", ""),
            }
        }
    }

    fn or_dashes(s: &str) -> &str {
        if s.is_empty() { "--" } else { s }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::fake::FakeNmcli;
    use super::*;

    fn at(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    fn static_ip() -> StaticIp {
        StaticIp {
            addr: Ipv4Addr::new(192, 168, 1, 50),
            prefix: 24,
            gateway: Ipv4Addr::new(192, 168, 1, 1),
            dns: vec![Ipv4Addr::new(192, 168, 1, 1)],
        }
    }

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn a_rescan_turns_the_radio_on_first_because_raspberry_pi_os_ships_it_off() {
        let mut e = Engine::new(FakeNmcli::new());
        let r = e.handle(at(0), 1, &Request::WifiRescan, None);
        assert_eq!(r.event, Event::Done);
        assert_eq!(
            e.nmcli().calls,
            vec![
                s(&["radio", "wifi", "on"]),
                s(&["device", "wifi", "rescan"])
            ]
        );
    }

    #[test]
    fn failures_get_plain_wording() {
        for (stderr, words) in [
            (
                "Error: Connection activation failed: Secrets were required, but not provided.",
                "The password was not accepted",
            ),
            (
                "Error: No network with SSID 'x' found.",
                "That network is no longer in range",
            ),
            ("boom", "The box could not join that network"),
        ] {
            assert_eq!(explain_failure(stderr), words);
        }
    }

    #[test]
    fn the_password_is_in_no_argv_of_any_call() {
        let secret = "p w'd\"x-9f3";
        for hidden in [false, true] {
            let mut e = Engine::new(FakeNmcli::new());
            let req = Request::WifiConnect {
                ssid: "Cafe: Guest; $(id)".into(),
                hidden,
            };
            let r = e.handle(at(0), 2, &req, Some(secret));
            assert_eq!(r.event, Event::Done);
            for call in &e.nmcli().calls {
                assert!(
                    call.iter().all(|a| !a.contains(secret)),
                    "password in argv {call:?}"
                );
            }
            assert_eq!(e.nmcli().secrets, vec![passwd_file_text(secret)]);
        }
    }

    #[test]
    fn a_password_join_adds_the_profile_then_raises_it_with_the_secret_file() {
        let mut e = Engine::new(FakeNmcli::new());
        let req = Request::WifiConnect {
            ssid: "Quiet".into(),
            hidden: true,
        };
        e.handle(at(0), 2, &req, Some("pw"));
        assert_eq!(
            e.nmcli().mutating(),
            vec![
                s(&[
                    "connection",
                    "add",
                    "type",
                    "wifi",
                    "con-name",
                    "Quiet",
                    "ssid",
                    "Quiet",
                    "wifi-sec.key-mgmt",
                    "wpa-psk",
                    "wifi-sec.psk-flags",
                    "0",
                    "802-11-wireless.hidden",
                    "yes"
                ]),
                s(&["--wait", "30", "connection", "up", "id", "Quiet"]),
            ]
        );
    }

    #[test]
    fn an_open_hidden_network_uses_the_connect_verb_with_no_secret() {
        let mut e = Engine::new(FakeNmcli::new());
        let req = Request::WifiConnect {
            ssid: "Quiet".into(),
            hidden: true,
        };
        e.handle(at(0), 2, &req, None);
        assert_eq!(
            e.nmcli().mutating(),
            vec![s(&[
                "--wait", "30", "device", "wifi", "connect", "Quiet", "hidden", "yes"
            ])]
        );
        assert!(e.nmcli().secrets.is_empty());
    }

    #[test]
    fn a_saved_network_is_brought_up_without_a_password() {
        let mut e = Engine::new(FakeNmcli::new());
        let req = Request::WifiConnect {
            ssid: "Hollow Oak".into(),
            hidden: false,
        };
        let r = e.handle(at(0), 3, &req, None);
        assert_eq!(r.event, Event::Done);
        assert_eq!(
            e.nmcli().mutating(),
            vec![s(&["--wait", "30", "connection", "up", "id", "Hollow Oak"])]
        );
    }

    #[test]
    fn a_wrong_password_reports_it_and_drops_the_half_made_profile() {
        let mut f = FakeNmcli::new();
        f.fail_connect = Some("Error: Connection activation failed: Secrets were required".into());
        let mut e = Engine::new(f);
        let req = Request::WifiConnect {
            ssid: "Fresh".into(),
            hidden: false,
        };
        let r = e.handle(at(0), 4, &req, Some("wrong"));
        assert_eq!(r.event, Event::Failed);
        assert_eq!(r.message, "The password was not accepted");
        assert!(!e.nmcli().profiles.iter().any(|(n, _)| n == "Fresh"));
        assert_eq!(
            e.nmcli().mutating().last().unwrap(),
            &s(&["connection", "delete", "id", "Fresh"])
        );
    }

    #[test]
    fn a_wrong_password_keeps_an_older_saved_profile() {
        let mut f = FakeNmcli::new();
        f.fail_connect = Some("timeout".into());
        let mut e = Engine::new(f);
        let req = Request::WifiConnect {
            ssid: "Hollow Oak".into(),
            hidden: false,
        };
        let r = e.handle(at(0), 4, &req, Some("wrong"));
        assert_eq!(r.message, "The network did not answer in time");
        assert!(e.nmcli().profiles.iter().any(|(n, _)| n == "Hollow Oak"));
    }

    #[test]
    fn forget_deletes_only_saved_wifi_profiles() {
        let mut e = Engine::new(FakeNmcli::new());
        let r = e.handle(at(0), 5, &Request::WifiForget("Hollow Oak".into()), None);
        assert_eq!(r.event, Event::Done);
        let r = e.handle(
            at(0),
            6,
            &Request::WifiForget("Wired connection 1".into()),
            None,
        );
        assert_eq!(r.event, Event::Failed);
        let r = e.handle(at(0), 7, &Request::WifiForget("nope".into()), None);
        assert_eq!(r.event, Event::Failed);
        assert_eq!(
            e.nmcli().mutating(),
            vec![s(&["connection", "delete", "id", "Hollow Oak"])]
        );
    }

    #[test]
    fn disconnect_finds_the_wifi_device_itself() {
        let mut e = Engine::new(FakeNmcli::new());
        assert_eq!(
            e.handle(at(0), 8, &Request::WifiDisconnect, None).event,
            Event::Done
        );
        assert_eq!(
            e.nmcli().mutating(),
            vec![s(&["device", "disconnect", "wlan0"])]
        );
        let mut f = FakeNmcli::new();
        f.wifi_device_up = false;
        let mut e = Engine::new(f);
        assert_eq!(
            e.handle(at(0), 9, &Request::WifiDisconnect, None).event,
            Event::Failed
        );
        assert!(e.nmcli().mutating().is_empty());
    }

    #[test]
    fn hostname_runs_the_fixed_command() {
        let mut e = Engine::new(FakeNmcli::new());
        let r = e.handle(at(0), 1, &Request::SetHostname("living-room".into()), None);
        assert_eq!(r.event, Event::Done);
        assert_eq!(
            e.nmcli().mutating(),
            vec![s(&["general", "hostname", "living-room"])]
        );
    }

    #[test]
    fn static_applies_then_waits_for_a_confirm() {
        let mut e = Engine::new(FakeNmcli::new());
        let r = e.handle(at(100), 1, &Request::SetIpStatic(static_ip()), None);
        assert_eq!(r.event, Event::Pending);
        assert_eq!(r.revert_secs, 20);
        assert_eq!(
            e.nmcli().mutating(),
            vec![
                s(&[
                    "connection",
                    "modify",
                    "id",
                    "Wired connection 1",
                    "ipv4.method",
                    "manual",
                    "ipv4.addresses",
                    "192.168.1.50/24",
                    "ipv4.gateway",
                    "192.168.1.1",
                    "ipv4.dns",
                    "192.168.1.1"
                ]),
                s(&[
                    "--wait",
                    "30",
                    "connection",
                    "up",
                    "id",
                    "Wired connection 1"
                ]),
            ]
        );
        assert_eq!(e.deadline(), Some(at(120)));
    }

    #[test]
    fn an_unconfirmed_change_reverts_at_twenty_seconds() {
        let mut e = Engine::new(FakeNmcli::new());
        e.handle(at(100), 1, &Request::SetIpStatic(static_ip()), None);
        assert!(e.tick(at(119)).is_none());
        assert_eq!(e.nmcli().ipv4.method, "manual");
        let r = e.tick(at(120)).unwrap();
        assert_eq!(r.event, Event::Reverted);
        assert_eq!(r.id, 1);
        assert_eq!(e.nmcli().ipv4, Ipv4Settings::dhcp());
        assert!(e.pending().is_none());
        assert!(e.tick(at(500)).is_none());
    }

    #[test]
    fn a_confirmed_change_stays() {
        let mut e = Engine::new(FakeNmcli::new());
        e.handle(at(100), 1, &Request::SetIpStatic(static_ip()), None);
        let r = e.handle(at(110), 2, &Request::Confirm, None);
        assert_eq!(r.event, Event::Confirmed);
        assert_eq!(r.id, 1);
        assert!(e.tick(at(200)).is_none());
        assert_eq!(e.nmcli().ipv4.method, "manual");
    }

    #[test]
    fn a_second_change_cancels_the_first_timer_and_reverts_to_the_original() {
        let mut e = Engine::new(FakeNmcli::new());
        e.handle(at(100), 1, &Request::SetIpStatic(static_ip()), None);
        let mut other = static_ip();
        other.addr = Ipv4Addr::new(192, 168, 1, 60);
        e.handle(at(110), 2, &Request::SetIpStatic(other), None);
        assert!(e.tick(at(120)).is_none());
        assert!(e.tick(at(129)).is_none());
        let r = e.tick(at(130)).unwrap();
        assert_eq!(r.id, 2);
        assert_eq!(e.nmcli().ipv4, Ipv4Settings::dhcp());
    }

    #[test]
    fn the_revert_request_restores_at_once() {
        let mut f = FakeNmcli::new();
        f.ipv4 = Ipv4Settings::manual(&static_ip());
        let mut e = Engine::new(f);
        e.handle(at(0), 1, &Request::SetIpDhcp, None);
        assert_eq!(e.nmcli().ipv4.method, "auto");
        let r = e.handle(at(1), 2, &Request::Revert, None);
        assert_eq!(r.event, Event::Reverted);
        assert_eq!(e.nmcli().ipv4, Ipv4Settings::manual(&static_ip()));
        assert_eq!(
            e.handle(at(2), 3, &Request::Confirm, None).event,
            Event::Failed
        );
    }

    #[test]
    fn a_failed_apply_restores_and_reports() {
        let mut f = FakeNmcli::new();
        f.fail_up_with_method = Some("manual".into());
        let mut e = Engine::new(f);
        let r = e.handle(at(0), 1, &Request::SetIpStatic(static_ip()), None);
        assert_eq!(r.event, Event::Failed);
        assert_eq!(e.nmcli().ipv4, Ipv4Settings::dhcp());
        assert!(e.pending().is_none());
    }

    #[test]
    fn a_pending_change_survives_a_helper_restart() {
        let mut e = Engine::new(FakeNmcli::new());
        e.handle(at(0), 7, &Request::SetIpStatic(static_ip()), None);
        let text = e.pending_text().unwrap();
        let mut fresh = FakeNmcli::new();
        fresh.ipv4 = Ipv4Settings::manual(&static_ip());
        let mut e2 = Engine::new(fresh);
        let r = e2.recover(&text).unwrap();
        assert_eq!(r.event, Event::Reverted);
        assert_eq!(r.id, 7);
        assert_eq!(e2.nmcli().ipv4, Ipv4Settings::dhcp());
        assert!(e2.recover("garbage").is_none());
        assert!(e2.recover("id=1\nprofile=-x\nmethod=auto\n").is_none());
    }

    #[test]
    fn no_active_connection_changes_nothing() {
        let mut f = FakeNmcli::new();
        f.active.clear();
        let mut e = Engine::new(f);
        let r = e.handle(at(0), 1, &Request::SetIpDhcp, None);
        assert_eq!(r.event, Event::Failed);
        assert!(e.nmcli().mutating().is_empty());
    }

    #[test]
    fn terse_ipv4_settings_are_read_with_dashes_as_empty() {
        let got = Ipv4Settings::parse(
            "ipv4.method:manual\nipv4.addresses:10.0.0.5/24\nipv4.gateway:10.0.0.1\nipv4.dns:1.1.1.1,9.9.9.9\n",
        )
        .unwrap();
        assert_eq!(got.dns, "1.1.1.1,9.9.9.9");
        let auto = Ipv4Settings::parse(
            "ipv4.method:auto\nipv4.addresses:--\nipv4.gateway:--\nipv4.dns:--\n",
        )
        .unwrap();
        assert_eq!(auto, Ipv4Settings::dhcp());
        assert!(Ipv4Settings::parse("ipv4.method:disabled\n").is_none());
        assert!(Ipv4Settings::parse("ipv4.method:auto\nipv4.dns:$(x)\n").is_none());
    }

    #[test]
    fn device_names_are_checked() {
        assert!(device_name_ok("wlan0"));
        assert!(device_name_ok("wlp1s0"));
        assert!(!device_name_ok("-x"));
        assert!(!device_name_ok(""));
        assert!(!device_name_ok("a b"));
        assert!(!device_name_ok("averyveryverylongname"));
    }
}
