use crate::cec::{BROADCAST, Msg, op};

#[derive(Default)]
pub struct MonitorParser {
    pending: Option<Msg>,
    ours: u8,
}

fn paren_number(s: &str) -> Option<(u8, usize)> {
    let open = s.find('(')?;
    let close = s[open..].find(')')? + open;
    let n: u8 = s[open + 1..close].trim().parse().ok()?;
    Some((n, close + 1))
}

fn last_hex(s: &str) -> Option<u8> {
    let at = s.rfind("(0x")?;
    let rest = &s[at + 3..];
    let end = rest.find(')')?;
    u8::from_str_radix(&rest[..end], 16).ok()
}

fn power_byte(text: &str) -> Option<u8> {
    if let Some(b) = last_hex(text) {
        return Some(b);
    }
    match text.trim() {
        "on" => Some(0),
        "standby" => Some(1),
        _ => None,
    }
}

impl MonitorParser {
    pub fn new(our_logical: u8) -> MonitorParser {
        MonitorParser {
            pending: None,
            ours: our_logical,
        }
    }

    pub fn set_logical(&mut self, la: u8) {
        self.ours = la;
    }

    pub fn flush(&mut self) -> Option<Msg> {
        self.pending.take()
    }

    pub fn feed(&mut self, line: &str) -> Option<Msg> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let indented = line.starts_with(char::is_whitespace);
        if !indented
            && (trimmed.starts_with("Received from") || trimmed.starts_with("Transmitted by"))
        {
            let done = self.pending.take();
            self.pending = self.header(trimmed);
            return done;
        }
        if let Some(p) = self.pending.as_mut() {
            if p.opcode == 0xff
                && let Some(code) = last_hex(trimmed)
            {
                p.opcode = code;
                return None;
            }
            Self::param(p, trimmed);
        }
        None
    }

    fn header(&self, line: &str) -> Option<Msg> {
        let sent = line.starts_with("Transmitted by");
        let (from, after_from) = paren_number(line)?;
        let rest = &line[after_from..];
        let (to, tail) = match rest.find(" to ") {
            Some(i) => {
                let (to, used) = paren_number(&rest[i..])?;
                (to, &rest[i + used..])
            }
            None => (if sent { BROADCAST } else { self.ours }, rest),
        };
        let opcode = last_hex(tail).unwrap_or(0xff);
        Some(Msg {
            from,
            to,
            opcode,
            params: Vec::new(),
        })
    }

    fn param(p: &mut Msg, line: &str) {
        let Some((key, value)) = line.split_once(':') else {
            return;
        };
        let value = value.trim();
        match (p.opcode, key.trim()) {
            (op::USER_CONTROL_PRESSED, "ui-cmd") => {
                if let Some(b) = last_hex(value) {
                    p.params = vec![b];
                }
            }
            (op::REPORT_POWER_STATUS, "pwr-state") => {
                if let Some(b) = power_byte(value) {
                    p.params = vec![b];
                }
            }
            (op::SET_OSD_NAME, "name") => p.params = value.as_bytes().to_vec(),
            (op::ACTIVE_SOURCE | op::SET_STREAM_PATH, "phys-addr") => {
                if let Some(pa) = crate::cec::parse_phys(value) {
                    p.params = pa.to_be_bytes().to_vec();
                }
            }
            _ => {}
        }
    }
}

pub fn send_args(m: &Msg) -> Option<Vec<String>> {
    let to = m.to.to_string();
    let mut a = vec!["--to".to_string(), to];
    match m.opcode {
        op::IMAGE_VIEW_ON => a.push("--image-view-on".into()),
        op::TEXT_VIEW_ON => a.push("--text-view-on".into()),
        op::GIVE_POWER_STATUS => a.push("--give-device-power-status".into()),
        op::GIVE_OSD_NAME => a.push("--give-osd-name".into()),
        op::REPORT_POWER_STATUS => {
            let state = match m.params.first()? {
                0 => "on",
                1 => "standby",
                2 => "to-on",
                _ => "to-standby",
            };
            a.push(format!("--report-power-status=pwr-state={state}"));
        }
        op::ACTIVE_SOURCE => {
            let pa = crate::cec::format_phys(u16::from_be_bytes([
                *m.params.first()?,
                *m.params.get(1)?,
            ]));
            a.push(format!("--active-source=phys-addr={pa}"));
        }
        op::SET_OSD_NAME => {
            let name = String::from_utf8_lossy(&m.params);
            a.push(format!("--set-osd-name=name={name}"));
        }
        op::CEC_VERSION => a.push("--cec-version=cec-version=1.4".into()),
        op::DEVICE_VENDOR_ID => a.push("--device-vendor-id=vendor-id=0".into()),
        op::REPORT_PHYSICAL_ADDRESS => {
            let pa = crate::cec::format_phys(u16::from_be_bytes([
                *m.params.first()?,
                *m.params.get(1)?,
            ]));
            a.push(format!(
                "--report-physical-addr=phys-addr={pa},prim-devtype=playback"
            ));
        }
        op::FEATURE_ABORT => {
            let op = m.params.first()?;
            a.push(format!(
                "--feature-abort=opcode=0x{op:02x},reason=unrecognized-op"
            ));
        }
        _ => return None,
    }
    Some(a)
}

pub fn parse_phys_line(cec_ctl_output: &str) -> Option<u16> {
    cec_ctl_output.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim() == "Physical Address" {
            crate::cec::parse_phys(v)
        } else {
            None
        }
    })
}

pub fn parse_logical_line(cec_ctl_output: &str) -> Option<u8> {
    cec_ctl_output.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim() == "Logical Addresses" || k.trim() == "Logical Address" {
            let digits: String = v
                .trim()
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        } else {
            None
        }
    })
}
