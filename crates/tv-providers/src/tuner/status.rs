use serde_json::Value;

use super::{Reading, System};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontendStatus {
    pub index: u32,
    pub name: String,
    pub system: Option<System>,
    pub in_use: bool,
    pub freq_khz: u32,
    pub reading: Reading,
    pub has_reading: bool,
}

impl FrontendStatus {
    pub fn line(&self) -> String {
        let kind = self.system.map(|s| s.label()).unwrap_or("idle");
        if !self.in_use {
            return format!("Tuner {} {}, free", self.index + 1, kind);
        }
        format!(
            "Tuner {} {}, in use by another client, {} MHz, {}, level {}%, quality {}%",
            self.index + 1,
            kind,
            self.freq_khz / 1000,
            if self.reading.locked {
                "locked"
            } else {
                "no lock"
            },
            self.reading.strength,
            self.reading.quality
        )
    }
}

pub const SATIP_MAX_STRENGTH: u32 = 255;
pub const SATIP_MAX_QUALITY: u32 = 15;

pub fn reading_from_satip(level: u32, lock: u32, quality: u32) -> Reading {
    Reading {
        locked: lock != 0,
        strength: (level.min(SATIP_MAX_STRENGTH) * 100 / SATIP_MAX_STRENGTH) as u8,
        quality: (quality.min(SATIP_MAX_QUALITY) * 100 / SATIP_MAX_QUALITY) as u8,
    }
}

pub fn parse_tuner_status(text: &str) -> Option<(u32, Reading)> {
    let at = text.find("tuner=")?;
    let rest = &text[at + 6..];
    let rest = rest.split([';', '\r', '\n', '"']).next()?;
    let mut f = rest.split(',');
    let fe: u32 = f.next()?.trim().parse().ok()?;
    let level: u32 = f.next()?.trim().parse().ok()?;
    let lock: u32 = f.next()?.trim().parse().ok()?;
    let quality: u32 = f.next()?.trim().parse().ok()?;
    let mut level = level;
    let mut quality = quality;
    if level == 0 && lock > 0 && quality > 0 {
        level = 1;
    }
    if quality == 0 && level > 0 && lock > 0 {
        quality = 7;
    }
    Some((fe, reading_from_satip(level, lock, quality)))
}

fn system_of_code(code: i64) -> Option<System> {
    match code {
        5 => Some(System::DvbS),
        6 => Some(System::DvbS2),
        3 => Some(System::DvbT),
        16 => Some(System::DvbT2),
        1 | 14 => Some(System::DvbC),
        _ => None,
    }
}

pub fn parse_minisatip_state(text: &str) -> Option<Vec<FrontendStatus>> {
    let v: Value = serde_json::from_str(text).ok()?;
    let names = v.get("ad_adapter_names")?.as_array()?;
    let ints = |key: &str, i: usize| -> i64 {
        v.get(key)
            .and_then(|a| a.get(i))
            .and_then(Value::as_i64)
            .unwrap_or(0)
    };
    let mut out = Vec::new();
    for (i, n) in names.iter().enumerate() {
        let name = n.as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            continue;
        }
        let pids = v
            .get("ad_pids")
            .and_then(|a| a.get(i))
            .and_then(Value::as_str)
            .unwrap_or("");
        let in_use = ints("ad_freq", i) > 0 || (!pids.is_empty() && pids != "none");
        let strength = ints("ad_strength", i).clamp(0, 255) as u32;
        let mut snr = ints("ad_snr", i).clamp(0, 65535) as u32;
        if snr > 15 {
            snr >>= 4;
        }
        let tuned = in_use && ints("ad_freq", i) > 0;
        out.push(FrontendStatus {
            index: i as u32,
            name,
            system: if tuned {
                system_of_code(ints("ad_sys", i))
            } else {
                None
            },
            in_use,
            freq_khz: (ints("ad_freq", i).max(0) as u32) * 1000,
            reading: reading_from_satip(strength, (strength > 0 && snr > 0) as u32, snr),
            has_reading: true,
        });
    }
    Some(out)
}

pub fn no_free_frontend(rows: &[FrontendStatus], wanted_khz: u32) -> bool {
    !rows.is_empty()
        && rows
            .iter()
            .all(|f| f.in_use && f.freq_khz / 1000 != wanted_khz / 1000)
}

pub const NO_FREE_FRONTEND: &str = "No free tuner. Every frontend is in use by another client. Stop the other stream or wait for it to end, then try again";

pub fn parse_hdhomerun_status(text: &str) -> Vec<FrontendStatus> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for it in items {
        let Some(res) = it["Resource"].as_str() else {
            continue;
        };
        let Some(n) = res
            .strip_prefix("tuner")
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let in_use = it.get("VctNumber").is_some() || it.get("TargetIP").is_some();
        let strength = it["SignalStrengthPercent"].as_u64();
        let quality = it["SignalQualityPercent"].as_u64();
        let reading = match (strength, quality) {
            (Some(s), Some(q)) => Some(Reading {
                locked: s > 0 && q > 0,
                strength: s.min(100) as u8,
                quality: q.min(100) as u8,
            }),
            _ => None,
        };
        out.push(FrontendStatus {
            index: n,
            name: format!("HDHomeRun tuner {n}"),
            system: None,
            in_use,
            freq_khz: it["Frequency"].as_u64().unwrap_or(0) as u32 / 1000,
            reading: reading.unwrap_or_default(),
            has_reading: reading.is_some(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINISATIP: &str = include_str!("../../tests/fixtures/satip/minisatip_state.json");

    #[test]
    fn the_real_minisatip_state_lists_two_idle_dvbs2_frontends() {
        let f = parse_minisatip_state(MINISATIP).unwrap();
        assert_eq!(f.len(), 2);
        assert!(f[0].name.starts_with("TurboSight TBS 6522"));
        assert!(!f[0].in_use && !f[1].in_use);
        assert_eq!(f[0].line(), "Tuner 1 idle, free");
    }

    #[test]
    fn every_busy_minisatip_frontend_means_no_free_tuner() {
        let busy = MINISATIP
            .replacen("\"ad_freq\":[0,0,", "\"ad_freq\":[10714,11000,", 1)
            .replacen(
                "\"ad_pids\":[\"\",\"\",",
                "\"ad_pids\":[\"0,17\",\"0,18\",",
                1,
            );
        let f = parse_minisatip_state(&busy).unwrap();
        assert!(f.iter().all(|x| x.in_use));
        assert!(no_free_frontend(&f, 10_847_000));
        assert!(!no_free_frontend(&f, 10_714_000));
        let idle = parse_minisatip_state(MINISATIP).unwrap();
        assert!(!no_free_frontend(&idle, 10_847_000));
        assert!(!no_free_frontend(&[], 10_847_000));
    }

    #[test]
    fn a_frontend_left_enabled_after_a_stream_ended_is_not_in_use() {
        let stale = MINISATIP
            .replacen("\"ad_enabled\":[0,", "\"ad_enabled\":[1,", 1)
            .replacen("\"ad_strength\":[0,", "\"ad_strength\":[23,", 1)
            .replacen("\"ad_pids\":[\"\",", "\"ad_pids\":[\"none\",", 1);
        let f = parse_minisatip_state(&stale).unwrap();
        assert!(!f[0].in_use);
        assert_eq!(f[0].line(), "Tuner 1 idle, free");
    }

    #[test]
    fn a_busy_minisatip_frontend_shows_in_use_with_level_and_quality() {
        let busy = MINISATIP
            .replacen("\"ad_enabled\":[0,", "\"ad_enabled\":[1,", 1)
            .replacen("\"ad_freq\":[0,", "\"ad_freq\":[10714,", 1)
            .replacen("\"ad_strength\":[0,", "\"ad_strength\":[204,", 1)
            .replacen("\"ad_snr\":[0,", "\"ad_snr\":[120,", 1)
            .replacen("\"ad_sys\":[0,", "\"ad_sys\":[6,", 1);
        let f = parse_minisatip_state(&busy).unwrap();
        assert!(f[0].in_use);
        assert_eq!(f[0].system, Some(System::DvbS2));
        assert_eq!(f[0].freq_khz, 10_714_000);
        assert_eq!(f[0].reading.strength, 80);
        assert_eq!(f[0].reading.quality, 46);
        assert!(f[0].reading.locked);
        assert!(f[0].line().contains("in use by another client"));
        assert!(!f[1].in_use);
    }

    #[test]
    fn satip_tuner_strings_map_level_lock_and_quality() {
        type Want = Option<(u32, u8, bool, u8)>;
        let table: &[(&str, Want)] = &[
            (
                "ver=1.0;src=1;tuner=1,240,1,15,10744,h,dvbs2,8psk,on,0.35,22000,34;pids=0",
                Some((1, 94, true, 100)),
            ),
            (
                "ver=1.0;src=1;tuner=2,0,0,0,0,,,,,,,;pids=",
                Some((2, 0, false, 0)),
            ),
            (
                "ver=1.0;src=1;tuner=1,0,1,15,10744,h,dvbs,qpsk,off,0.35,22000,56;pids=0",
                Some((1, 0, true, 100)),
            ),
            (
                "ver=1.2;src=1;tuner=1,106,1,0,538.00,8,dvbc,256qam,6900,,,,1;pids=0",
                Some((1, 41, true, 46)),
            ),
            ("ver=1.0;src=1;tuner=1,200;pids=0", None),
            ("nothing", None),
        ];
        for (text, want) in table {
            let got = parse_tuner_status(text).map(|(fe, r)| (fe, r.strength, r.locked, r.quality));
            assert_eq!(got, *want, "{text}");
        }
    }

    #[test]
    fn hdhomerun_status_unverified_against_a_device_ignores_unknown_fields_and_gives_none_for_missing_signal()
     {
        let text = r#"[{"Resource":"tuner0","NewField":{"a":1},"Frequency":575000000},{"Resource":"tuner1","SignalStrengthPercent":50},{"Resource":"tuner2","SignalStrengthPercent":"x","SignalQualityPercent":70},{"nothing":1},{"Resource":"audio"}]"#;
        let f = parse_hdhomerun_status(text);
        assert_eq!(f.len(), 3);
        assert!(f.iter().all(|x| !x.has_reading));
        assert_eq!(f[0].freq_khz, 575_000);
        assert!(parse_hdhomerun_status("{}").is_empty());
    }

    #[test]
    fn hdhomerun_status_unverified_against_a_device_maps_to_the_same_reading() {
        let text = r#"[{"Resource":"tuner0","VctNumber":"5.1","VctName":"WCBS-HD","Frequency":575000000,"SignalStrengthPercent":88,"SignalQualityPercent":95,"SymbolQualityPercent":100,"TargetIP":"192.168.1.5"},{"Resource":"tuner1"}]"#;
        let f = parse_hdhomerun_status(text);
        assert_eq!(f.len(), 2);
        assert!(f[0].in_use && f[0].reading.locked);
        assert_eq!((f[0].reading.strength, f[0].reading.quality), (88, 95));
        assert_eq!(f[0].freq_khz, 575_000);
        assert!(!f[1].in_use);
        assert!(parse_hdhomerun_status("x").is_empty());
    }
}
