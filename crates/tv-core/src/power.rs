pub const UNDERVOLTAGE_NOW: u32 = 1 << 0;
pub const THROTTLED_NOW: u32 = 1 << 2;
pub const UNDERVOLTAGE_SINCE_BOOT: u32 = 1 << 16;
pub const THROTTLED_SINCE_BOOT: u32 = 1 << 18;

pub const DRIVER_POLL_SECS: f32 = 2.0;

pub const WEAK_SUPPLY: &str =
    "The power supply is too weak: the box is slowing itself down. Use the official 27 W supply.";

pub const POWER_DROP: &str = "The last start ended by a power drop. Try the official power supply.";

pub const HISTORY_LINES: usize = 50;

const RESTART_WINDOW_SECS: u64 = 3600;
const CLOCK_SLACK_SECS: u64 = 60;

pub fn restarts_label(boots: &str, now: u64, uptime: u64) -> Option<String> {
    let mut times = Vec::new();
    for line in boots.lines() {
        let field = |key: &str| {
            line.split_whitespace()
                .find_map(|p| p.strip_prefix(key)?.parse::<u64>().ok())
        };
        if let (Some(boot), Some(time)) = (field("boot="), field("time=")) {
            times.push((boot, time));
        }
    }
    let &(_, latest) = times.last()?;
    let unknown = || Some("restart time unknown, the clock changed".to_string());
    if now.saturating_sub(uptime).abs_diff(latest) > CLOCK_SLACK_SECS {
        return unknown();
    }
    let mut after = latest;
    let mut n = 0;
    for &(boot, time) in times.iter().rev() {
        if time > after {
            return unknown();
        }
        if now.saturating_sub(time) > RESTART_WINDOW_SECS {
            break;
        }
        n += usize::from(boot > 1);
        after = time;
    }
    let unit = if n == 1 { "time" } else { "times" };
    Some(format!("restarted {n} {unit} in the last hour"))
}

pub fn parse_throttled(text: &str) -> Option<u32> {
    let t = text.trim();
    let t = t.strip_prefix("throttled=").unwrap_or(t);
    u32::from_str_radix(t.trim_start_matches("0x"), 16).ok()
}

pub fn parse_alarm(text: &str) -> Option<bool> {
    match text.trim() {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    pub throttled: Option<u32>,
    pub alarm: Option<bool>,
}

impl Sample {
    pub fn weak_now(&self) -> bool {
        self.alarm == Some(true)
            || self
                .throttled
                .is_some_and(|t| t & (UNDERVOLTAGE_NOW | THROTTLED_NOW) != 0)
    }

    pub fn weak_since_boot(&self) -> bool {
        self.throttled
            .is_some_and(|t| t & (UNDERVOLTAGE_SINCE_BOOT | THROTTLED_SINCE_BOOT) != 0)
    }

    pub fn readable(&self) -> bool {
        self.throttled.is_some() || self.alarm.is_some()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Boot {
    pub id: String,
    pub weak: bool,
    pub told: bool,
    pub told_drop: bool,
}

impl Boot {
    fn line(&self) -> String {
        format!(
            "boot={} weak={} told={} told_drop={}",
            self.id,
            u8::from(self.weak),
            u8::from(self.told),
            u8::from(self.told_drop)
        )
    }

    fn parse(line: &str) -> Option<Boot> {
        let mut b = Boot::default();
        for part in line.split_whitespace() {
            let (k, v) = part.split_once('=')?;
            match k {
                "boot" => b.id = v.to_string(),
                "weak" => b.weak = v == "1",
                "told" => b.told = v == "1",
                "told_drop" => b.told_drop = v == "1",
                _ => {}
            }
        }
        (!b.id.is_empty()).then_some(b)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub boots: Vec<Boot>,
}

impl History {
    pub fn parse(text: &str) -> History {
        History {
            boots: text.lines().filter_map(Boot::parse).collect(),
        }
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for b in &self.boots {
            out.push_str(&b.line());
            out.push('\n');
        }
        out
    }

    pub fn current(&mut self, id: &str) -> &mut Boot {
        if self.boots.last().is_none_or(|b| b.id != id) {
            self.boots.retain(|b| b.id != id);
            self.boots.push(Boot {
                id: id.to_string(),
                ..Boot::default()
            });
            let extra = self.boots.len().saturating_sub(HISTORY_LINES);
            self.boots.drain(..extra);
        }
        self.boots.last_mut().unwrap()
    }

    pub fn weak_boots(&self) -> usize {
        self.boots.iter().filter(|b| b.weak).count()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    None,
    Toast(&'static str),
}

pub fn note(history: &mut History, boot_id: &str, sample: Sample, dropped: bool) -> Notice {
    let boot = history.current(boot_id);
    if sample.weak_now() || sample.weak_since_boot() {
        boot.weak = true;
    }
    if boot.weak && !boot.told {
        boot.told = true;
        return Notice::Toast(WEAK_SUPPLY);
    }
    if dropped && !boot.weak && !boot.told_drop {
        boot.told_drop = true;
        return Notice::Toast(POWER_DROP);
    }
    Notice::None
}

pub fn status(sample: Sample, history: &History) -> (String, String) {
    let value = if !sample.readable() {
        "Unknown"
    } else if sample.weak_now() {
        "Too weak now"
    } else if history.boots.last().is_some_and(|b| b.weak) || sample.weak_since_boot() {
        "Was too weak this boot"
    } else {
        "Good"
    };
    let weak = history.weak_boots();
    let record = match (history.boots.len(), weak) {
        (0, _) => String::new(),
        (n, 0) => format!("No weak supply on the last {n} boots"),
        (n, w) => format!("Too weak on {w} of the last {n} boots"),
    };
    let hint = if value == "Good" || value == "Unknown" {
        record
    } else if record.is_empty() {
        WEAK_SUPPLY.to_string()
    } else {
        format!("{WEAK_SUPPLY} {record}")
    };
    (value.to_string(), hint)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PI_BAD_SUPPLY: &str = "throttled=0x50005";
    const PI_AFTER_SWAP: &str = "throttled=0x50000";

    #[test]
    fn the_firmware_flags_read_from_the_real_values() {
        assert_eq!(parse_throttled(PI_BAD_SUPPLY), Some(0x50005));
        assert_eq!(parse_throttled("0x0\n"), Some(0));
        assert_eq!(parse_throttled("junk"), None);
        let bad = Sample {
            throttled: Some(0x50005),
            alarm: None,
        };
        assert!(bad.weak_now() && bad.weak_since_boot());
        let swapped = Sample {
            throttled: parse_throttled(PI_AFTER_SWAP),
            alarm: None,
        };
        assert!(!swapped.weak_now() && swapped.weak_since_boot());
        let good = Sample {
            throttled: Some(0),
            alarm: Some(false),
        };
        assert!(!good.weak_now() && !good.weak_since_boot());
    }

    #[test]
    fn the_hwmon_alarm_alone_is_enough() {
        assert_eq!(parse_alarm("1\n"), Some(true));
        assert_eq!(parse_alarm("0"), Some(false));
        assert_eq!(parse_alarm(""), None);
        let s = Sample {
            throttled: None,
            alarm: Some(true),
        };
        assert!(s.weak_now());
    }

    #[test]
    fn the_toast_comes_once_per_boot() {
        let mut h = History::default();
        let weak = Sample {
            throttled: None,
            alarm: Some(true),
        };
        let fine = Sample {
            throttled: None,
            alarm: Some(false),
        };
        assert_eq!(note(&mut h, "a", fine, false), Notice::None);
        assert_eq!(note(&mut h, "a", weak, false), Notice::Toast(WEAK_SUPPLY));
        assert_eq!(note(&mut h, "a", weak, false), Notice::None);
        assert_eq!(note(&mut h, "a", fine, false), Notice::None);
        let reread = History::parse(&h.text());
        let mut h = reread;
        assert_eq!(
            note(&mut h, "a", weak, false),
            Notice::None,
            "a restart of the app in the same boot"
        );
        assert_eq!(
            note(&mut h, "b", weak, false),
            Notice::Toast(WEAK_SUPPLY),
            "the next boot"
        );
        assert_eq!(h.boots.len(), 2);
    }

    #[test]
    fn the_history_keeps_the_last_fifty_boots() {
        let mut h = History::default();
        let fine = Sample::default();
        for i in 0..60 {
            note(&mut h, &format!("boot{i}"), fine, false);
        }
        assert_eq!(h.boots.len(), HISTORY_LINES);
        assert_eq!(h.boots[0].id, "boot10");
        assert_eq!(History::parse(&h.text()), h);
    }

    #[test]
    fn the_settings_row_says_what_the_user_can_do() {
        let mut h = History::default();
        let weak = Sample {
            throttled: Some(0x50005),
            alarm: None,
        };
        note(&mut h, "a", weak, false);
        let (value, hint) = status(weak, &h);
        assert_eq!(value, "Too weak now");
        assert!(hint.starts_with(WEAK_SUPPLY), "{hint}");
        assert!(
            hint.ends_with("Too weak on 1 of the last 1 boots"),
            "{hint}"
        );
        let after = Sample {
            throttled: Some(0),
            alarm: Some(false),
        };
        note(&mut h, "b", after, false);
        assert_eq!(
            status(after, &h),
            ("Good".into(), "Too weak on 1 of the last 2 boots".into())
        );
        assert_eq!(status(Sample::default(), &History::default()).0, "Unknown");
    }

    #[test]
    fn the_message_has_no_dashes() {
        assert!(!WEAK_SUPPLY.contains('-') && !WEAK_SUPPLY.contains('\u{2014}'));
    }
}
