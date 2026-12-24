use std::net::Ipv4Addr;
use std::time::Duration;

pub const REVERT_AFTER: Duration = Duration::from_secs(20);
pub const REPLY_LIMIT: Duration = Duration::from_secs(45);
pub const REQUEST_FILE: &str = "net-request";
pub const SECRET_FILE: &str = "net-secret";
pub const REPLY_FILE: &str = "net-reply";
pub const MAX_REQUEST_BYTES: usize = 512;
pub const MAX_SSID_BYTES: usize = 32;
pub const MAX_NAME_BYTES: usize = 64;
pub const MAX_SECRET_BYTES: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticIp {
    pub addr: Ipv4Addr,
    pub prefix: u8,
    pub gateway: Ipv4Addr,
    pub dns: Vec<Ipv4Addr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    WifiRescan,
    WifiConnect { ssid: String, hidden: bool },
    WifiForget(String),
    WifiDisconnect,
    SetIpDhcp,
    SetIpStatic(StaticIp),
    SetHostname(String),
    Confirm,
    Revert,
}

impl Request {
    pub fn takes_secret(&self) -> bool {
        matches!(self, Request::WifiConnect { .. })
    }

    pub fn line(&self, id: u64) -> String {
        let body = match self {
            Request::WifiRescan => "wifi-rescan".to_string(),
            Request::WifiConnect { ssid, hidden } => {
                format!(
                    "{} {ssid}",
                    if *hidden {
                        "wifi-connect-hidden"
                    } else {
                        "wifi-connect"
                    }
                )
            }
            Request::WifiForget(n) => format!("wifi-forget {n}"),
            Request::WifiDisconnect => "wifi-disconnect".to_string(),
            Request::SetIpDhcp => "set-ip dhcp".to_string(),
            Request::SetIpStatic(s) => {
                let mut out = format!("set-ip static {}/{} {}", s.addr, s.prefix, s.gateway);
                for d in &s.dns {
                    out.push_str(&format!(" {d}"));
                }
                out
            }
            Request::SetHostname(h) => format!("set-hostname {h}"),
            Request::Confirm => "confirm".to_string(),
            Request::Revert => "revert".to_string(),
        };
        format!("{id} {body}\n")
    }
}

fn clean_text(text: &str, max: usize) -> Result<(), &'static str> {
    if text.is_empty() {
        return Err("empty name");
    }
    if text.len() > max {
        return Err("name too long");
    }
    if text.chars().any(|c| c.is_control()) {
        return Err("control character");
    }
    if text.starts_with('-') {
        return Err("name looks like an option");
    }
    Ok(())
}

pub fn valid_ssid(ssid: &str) -> Result<(), &'static str> {
    clean_text(ssid, MAX_SSID_BYTES)
}

pub fn valid_profile_name(name: &str) -> Result<(), &'static str> {
    clean_text(name, MAX_NAME_BYTES)
}

pub fn valid_secret(secret: &str) -> Result<(), &'static str> {
    if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
        return Err("bad password length");
    }
    if secret.chars().any(|c| c.is_control()) {
        return Err("control character");
    }
    Ok(())
}

pub fn valid_hostname(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > 63 {
        return Err("The name must be 1 to 63 characters");
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Use letters, digits and hyphens only");
    }
    if name.starts_with('-') || name.ends_with('-') {
        return Err("The name cannot start or end with a hyphen");
    }
    Ok(())
}

pub fn prefix_mask(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - prefix as u32)
    }
}

pub fn parse_prefix(text: &str) -> Result<u8, String> {
    let t = text.trim().trim_start_matches('/');
    if t.contains('.') {
        let mask: Ipv4Addr = t
            .parse()
            .map_err(|_| "The netmask is not valid".to_string())?;
        let m = u32::from(mask);
        if m.leading_ones() + m.trailing_zeros() != 32 {
            return Err("The netmask is not valid".into());
        }
        return check_prefix(m.leading_ones() as u8);
    }
    let n: u8 = t
        .parse()
        .map_err(|_| "The prefix must be a number from 8 to 30".to_string())?;
    check_prefix(n)
}

fn check_prefix(n: u8) -> Result<u8, String> {
    if (8..=30).contains(&n) {
        Ok(n)
    } else {
        Err("The prefix must be from 8 to 30".into())
    }
}

fn parse_v4(text: &str, what: &str) -> Result<Ipv4Addr, String> {
    text.trim()
        .parse()
        .map_err(|_| format!("{what} is not a valid IPv4 address"))
}

impl StaticIp {
    pub fn from_fields(
        addr: &str,
        prefix: &str,
        gateway: &str,
        dns1: &str,
        dns2: &str,
    ) -> Result<StaticIp, String> {
        let addr = parse_v4(addr, "The address")?;
        let prefix = parse_prefix(prefix)?;
        let gateway = parse_v4(gateway, "The gateway")?;
        let mut dns = Vec::new();
        for (text, label) in [(dns1, "DNS 1"), (dns2, "DNS 2")] {
            if !text.trim().is_empty() {
                dns.push(parse_v4(text, label)?);
            }
        }
        let s = StaticIp {
            addr,
            prefix,
            gateway,
            dns,
        };
        s.check()?;
        Ok(s)
    }

    pub fn network(&self) -> u32 {
        u32::from(self.addr) & prefix_mask(self.prefix)
    }

    pub fn broadcast(&self) -> u32 {
        self.network() | !prefix_mask(self.prefix)
    }

    pub fn check(&self) -> Result<(), String> {
        check_prefix(self.prefix)?;
        for (a, label) in [(self.addr, "The address"), (self.gateway, "The gateway")] {
            if a.is_unspecified() {
                return Err(format!("{label} cannot be 0.0.0.0"));
            }
            if a.is_loopback() || a.is_multicast() || a.is_broadcast() || a.octets()[0] >= 240 {
                return Err(format!("{label} is not a usable host address"));
            }
            if a.is_link_local() {
                return Err(format!("{label} cannot be a link local address"));
            }
        }
        let mask = prefix_mask(self.prefix);
        if u32::from(self.gateway) & mask != self.network() {
            return Err("The address and the gateway must be in the same subnet".into());
        }
        for (a, label) in [
            (u32::from(self.addr), "address"),
            (u32::from(self.gateway), "gateway"),
        ] {
            if a == self.network() {
                return Err(format!("The {label} cannot be the network address"));
            }
            if a == self.broadcast() {
                return Err(format!("The {label} cannot be the broadcast address"));
            }
        }
        if self.addr == self.gateway {
            return Err("The address and the gateway must differ".into());
        }
        if self.dns.len() > 2 {
            return Err("At most two DNS servers".into());
        }
        for d in &self.dns {
            if d.is_unspecified() || d.is_broadcast() || d.is_multicast() || d.is_loopback() {
                return Err("A DNS server address is not usable".into());
            }
        }
        Ok(())
    }
}

fn single_line(bytes: &[u8]) -> Result<&str, &'static str> {
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err("request too long");
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "not utf-8")?;
    let text = text.strip_suffix('\n').unwrap_or(text);
    if text.chars().any(|c| c.is_control()) {
        return Err("control character");
    }
    Ok(text)
}

pub fn parse_request(bytes: &[u8]) -> Result<(u64, Request), &'static str> {
    let text = single_line(bytes)?;
    let (id, rest) = text.split_once(' ').ok_or("missing verb")?;
    if id.is_empty() || id.len() > 10 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("bad request id");
    }
    let id: u64 = id.parse().map_err(|_| "bad request id")?;
    let (verb, args) = match rest.split_once(' ') {
        Some((v, a)) => (v, Some(a)),
        None => (rest, None),
    };
    let none = |args: Option<&str>| args.is_none().then_some(()).ok_or("unexpected argument");
    let req = match verb {
        "wifi-rescan" => {
            none(args)?;
            Request::WifiRescan
        }
        "wifi-disconnect" => {
            none(args)?;
            Request::WifiDisconnect
        }
        "confirm" => {
            none(args)?;
            Request::Confirm
        }
        "revert" => {
            none(args)?;
            Request::Revert
        }
        "wifi-connect" | "wifi-connect-hidden" => {
            let ssid = args.ok_or("missing ssid")?;
            valid_ssid(ssid)?;
            Request::WifiConnect {
                ssid: ssid.to_string(),
                hidden: verb == "wifi-connect-hidden",
            }
        }
        "wifi-forget" => {
            let name = args.ok_or("missing name")?;
            valid_profile_name(name)?;
            Request::WifiForget(name.to_string())
        }
        "set-hostname" => {
            let name = args.ok_or("missing name")?;
            valid_hostname(name).map_err(|_| "bad hostname")?;
            Request::SetHostname(name.to_string())
        }
        "set-ip" => parse_set_ip(args.ok_or("missing mode")?)?,
        _ => return Err("unknown verb"),
    };
    Ok((id, req))
}

fn parse_set_ip(args: &str) -> Result<Request, &'static str> {
    let mut parts = args.split(' ');
    match parts.next() {
        Some("dhcp") => {
            if parts.next().is_some() {
                return Err("unexpected argument");
            }
            Ok(Request::SetIpDhcp)
        }
        Some("static") => {
            let cidr = parts.next().ok_or("missing address")?;
            let (addr, prefix) = cidr.split_once('/').ok_or("missing prefix")?;
            let addr: Ipv4Addr = addr.parse().map_err(|_| "bad address")?;
            if prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_digit()) {
                return Err("bad prefix");
            }
            let prefix: u8 = prefix.parse().map_err(|_| "bad prefix")?;
            let gateway: Ipv4Addr = parts
                .next()
                .ok_or("missing gateway")?
                .parse()
                .map_err(|_| "bad gateway")?;
            let mut dns = Vec::new();
            for d in parts {
                dns.push(d.parse::<Ipv4Addr>().map_err(|_| "bad dns")?);
            }
            let s = StaticIp {
                addr,
                prefix,
                gateway,
                dns,
            };
            s.check().map_err(|_| "static address rejected")?;
            Ok(Request::SetIpStatic(s))
        }
        _ => Err("unknown mode"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Done,
    Failed,
    Pending,
    Confirmed,
    Reverted,
}

impl Event {
    fn word(self) -> &'static str {
        match self {
            Event::Done => "done",
            Event::Failed => "failed",
            Event::Pending => "pending",
            Event::Confirmed => "confirmed",
            Event::Reverted => "reverted",
        }
    }

    fn of(word: &str) -> Option<Event> {
        Some(match word {
            "done" => Event::Done,
            "failed" => Event::Failed,
            "pending" => Event::Pending,
            "confirmed" => Event::Confirmed,
            "reverted" => Event::Reverted,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub id: u64,
    pub event: Event,
    pub message: String,
    pub revert_secs: u32,
}

impl Reply {
    pub fn new(id: u64, event: Event, message: &str) -> Reply {
        Reply {
            id,
            event,
            message: message.chars().filter(|c| !c.is_control()).collect(),
            revert_secs: 0,
        }
    }

    pub fn is_error(&self) -> bool {
        self.event == Event::Failed
    }

    pub fn to_text(&self) -> String {
        format!(
            "id={}\nevent={}\nrevert_secs={}\nmessage={}\n",
            self.id,
            self.event.word(),
            self.revert_secs,
            self.message
        )
    }

    pub fn parse(text: &str) -> Option<Reply> {
        let mut id = None;
        let mut event = None;
        let mut revert_secs = 0;
        let mut message = String::new();
        for line in text.lines() {
            let (k, v) = line.split_once('=')?;
            match k {
                "id" => id = v.parse().ok(),
                "event" => event = Event::of(v),
                "revert_secs" => revert_secs = v.parse().unwrap_or(0),
                "message" => message = v.to_string(),
                _ => {}
            }
        }
        Some(Reply {
            id: id?,
            event: event?,
            message,
            revert_secs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(line: &str) -> Request {
        parse_request(line.as_bytes()).unwrap().1
    }

    fn bad(line: &[u8]) {
        assert!(
            parse_request(line).is_err(),
            "accepted {:?}",
            String::from_utf8_lossy(line)
        );
    }

    #[test]
    fn every_verb_round_trips_through_its_line() {
        let st = StaticIp {
            addr: Ipv4Addr::new(192, 168, 1, 50),
            prefix: 24,
            gateway: Ipv4Addr::new(192, 168, 1, 1),
            dns: vec![Ipv4Addr::new(192, 168, 1, 1), Ipv4Addr::new(9, 9, 9, 9)],
        };
        let all = [
            Request::WifiRescan,
            Request::WifiConnect {
                ssid: "Hollow Oak 5G".into(),
                hidden: false,
            },
            Request::WifiConnect {
                ssid: "Cafe: Guest".into(),
                hidden: true,
            },
            Request::WifiForget("Hollow Oak 5G".into()),
            Request::WifiDisconnect,
            Request::SetIpDhcp,
            Request::SetIpStatic(st),
            Request::SetHostname("tvbench-1".into()),
            Request::Confirm,
            Request::Revert,
        ];
        for (i, r) in all.iter().enumerate() {
            let line = r.line(i as u64 + 1);
            assert_eq!(
                parse_request(line.as_bytes()).unwrap(),
                (i as u64 + 1, r.clone())
            );
        }
    }

    #[test]
    fn hostile_ssids_are_refused_or_kept_whole() {
        for line in [
            "1 wifi-connect \n",
            "1 wifi-connect -x\n",
            "1 wifi-connect --ask\n",
            "1 wifi-connect a\nb\n",
            "1 wifi-connect a\u{0}b\n",
            "1 wifi-connect a\rb\n",
            "1 wifi-connect a\tb\n",
            "1 wifi-connect \u{1b}[31m\n",
            "1 wifi-connect aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
            "1 wifi-connect\n",
            "1 wifi-forget -rf\n",
            "1 wifi-forget\n",
        ] {
            bad(line.as_bytes());
        }
        for ssid in [
            "a;b",
            "$(reboot)",
            "`id`",
            "a\"b",
            "it's",
            "a|b&c",
            "a b",
            "-",
            "x -x",
        ] {
            let r = parse_request(format!("1 wifi-connect {ssid}\n").as_bytes());
            if ssid == "-" {
                assert!(r.is_err());
            } else {
                assert_eq!(
                    r.unwrap().1,
                    Request::WifiConnect {
                        ssid: ssid.into(),
                        hidden: false
                    }
                );
            }
        }
    }

    #[test]
    fn framing_and_unknown_input_is_refused() {
        for line in [
            "",
            "\n",
            "wifi-rescan\n",
            "x wifi-rescan\n",
            "99999999999 wifi-rescan\n",
            "1  wifi-rescan\n",
            "1 wifi-rescan now\n",
            "1 reboot\n",
            "1 confirm yes\n",
            "1 wifi-rescan\n2 wifi-rescan\n",
            "1 wifi-rescan\r\n",
            "1 set-ip\n",
            "1 set-ip dhcp extra\n",
            "1 set-ip auto\n",
            "1 set-hostname a_b\n",
            "1 set-hostname -a\n",
            "1 set-hostname a.b\n",
            "1 set-hostname $(id)\n",
            "1 set-hostname\n",
        ] {
            bad(line.as_bytes());
        }
        bad(&[0xff, 0xfe]);
        bad(&vec![b'a'; MAX_REQUEST_BYTES + 1]);
        let long = format!("1 set-hostname {}\n", "a".repeat(64));
        bad(long.as_bytes());
        let fine = format!("1 set-hostname {}\n", "a".repeat(63));
        assert!(parse_request(fine.as_bytes()).is_ok());
    }

    #[test]
    fn static_lines_are_parsed_strictly() {
        assert!(matches!(
            ok("7 set-ip static 10.0.0.5/24 10.0.0.1\n"),
            Request::SetIpStatic(_)
        ));
        for line in [
            "7 set-ip static 10.0.0.5 10.0.0.1\n",
            "7 set-ip static 10.0.0.5/ 10.0.0.1\n",
            "7 set-ip static 10.0.0.5/+24 10.0.0.1\n",
            "7 set-ip static 10.0.0.5/24\n",
            "7 set-ip static 10.0.0.5/24 10.0.0.1 x\n",
            "7 set-ip static 010.0.0.5/24 10.0.0.1\n",
            "7 set-ip static 10.0.0.5/24 10.0.0.1;reboot\n",
            "7 set-ip static 10.0.0.5/24 10.0.0.1 1.1.1.1 1.0.0.1 8.8.8.8\n",
            "7 set-ip static 10.0.0.5/24 10.1.0.1\n",
            "7 set-ip static 0.0.0.0/24 10.0.0.1\n",
            "7 set-ip static 10.0.0.5/33 10.0.0.1\n",
            "7 set-ip static 10.0.0.255/24 10.0.0.1\n",
            "7 set-ip static 10.0.0.5/24 10.0.0.5\n",
        ] {
            bad(line.as_bytes());
        }
    }

    #[test]
    fn static_validation_table() {
        let f = StaticIp::from_fields;
        let good = f("192.168.1.50", "24", "192.168.1.1", "1.1.1.1", "");
        assert_eq!(good.unwrap().dns, vec![Ipv4Addr::new(1, 1, 1, 1)]);
        assert_eq!(
            f("192.168.1.50", "255.255.255.0", "192.168.1.1", "", "")
                .unwrap()
                .prefix,
            24
        );
        assert_eq!(f("10.1.2.3", "/16", "10.1.0.1", "", "").unwrap().prefix, 16);
        let table: [(&str, &str, &str, &str, &str); 16] = [
            (
                "0.0.0.0",
                "24",
                "192.168.1.1",
                "",
                "address cannot be 0.0.0.0",
            ),
            (
                "192.168.1.50",
                "24",
                "0.0.0.0",
                "",
                "gateway cannot be 0.0.0.0",
            ),
            ("192.168.1.255", "24", "192.168.1.1", "", "broadcast"),
            ("192.168.1.0", "24", "192.168.1.1", "", "network address"),
            ("192.168.1.50", "24", "192.168.1.255", "", "broadcast"),
            ("192.168.1.50", "24", "192.168.2.1", "", "same subnet"),
            ("192.168.1.50", "24", "192.168.1.50", "", "must differ"),
            ("192.168.1.50", "255.0.255.0", "192.168.1.1", "", "netmask"),
            ("192.168.1.50", "31", "192.168.1.1", "", "prefix"),
            ("192.168.1.50", "7", "192.168.1.1", "", "prefix"),
            ("127.0.0.1", "24", "127.0.0.2", "", "usable"),
            ("169.254.1.5", "16", "169.254.1.1", "", "link local"),
            ("192.168.1.x", "24", "192.168.1.1", "", "valid IPv4"),
            ("192.168.1.50", "24", "192.168.1.1", "0.0.0.0", "DNS server"),
            ("192.168.1.50", "24", "192.168.1.1", "1.1.1", "DNS 1"),
            ("224.0.0.5", "24", "224.0.0.1", "", "usable"),
        ];
        for (a, p, g, d, want) in table {
            let err = f(a, p, g, d, "").unwrap_err();
            assert!(err.contains(want), "{a} {p} {g} {d}: {err}");
        }
    }

    #[test]
    fn hostname_rules() {
        for good in ["tvbench", "a", "Living-Room-2", &"a".repeat(63)] {
            assert!(valid_hostname(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "-a",
            "a-",
            "a b",
            "a_b",
            "a.b",
            "\u{e9}",
            &"a".repeat(64),
        ] {
            assert!(valid_hostname(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn replies_round_trip() {
        let mut r = Reply::new(5, Event::Pending, "Applied\nsecond");
        r.revert_secs = 20;
        assert_eq!(r.message, "Appliedsecond");
        assert_eq!(Reply::parse(&r.to_text()).unwrap(), r);
        assert!(Reply::parse("garbage").is_none());
    }
}
