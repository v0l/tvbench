use super::{Polarisation, Tune};

pub struct Plan {
    pub key: &'static str,
    pub label: &'static str,
    pub family: Family,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Satellite,
    Terrestrial,
    Cable,
}

pub const PLANS: &[Plan] = &[
    Plan {
        key: "astra-19.2e",
        label: "Astra 19.2E",
        family: Family::Satellite,
    },
    Plan {
        key: "astra-28.2e",
        label: "Astra 28.2E",
        family: Family::Satellite,
    },
    Plan {
        key: "hotbird-13e",
        label: "Hotbird 13E",
        family: Family::Satellite,
    },
    Plan {
        key: "uhf-8mhz-dvbt",
        label: "Terrestrial UHF 8 MHz, DVB-T",
        family: Family::Terrestrial,
    },
    Plan {
        key: "uhf-8mhz-dvbt2",
        label: "Terrestrial UHF 8 MHz, DVB-T2",
        family: Family::Terrestrial,
    },
    Plan {
        key: "cable-eu-64qam",
        label: "Cable Europe, 64 QAM",
        family: Family::Cable,
    },
    Plan {
        key: "cable-eu-256qam",
        label: "Cable Europe, 256 QAM",
        family: Family::Cable,
    },
];

pub fn choices() -> Vec<(&'static str, &'static str)> {
    PLANS.iter().map(|p| (p.key, p.label)).collect()
}

fn satellite_table(key: &str) -> Option<&'static str> {
    match key {
        "astra-19.2e" => Some(include_str!("plans/astra-19.2e.txt")),
        "astra-28.2e" => Some(include_str!("plans/astra-28.2e.txt")),
        "hotbird-13e" => Some(include_str!("plans/hotbird-13e.txt")),
        _ => None,
    }
}

fn pol_of(c: &str) -> Polarisation {
    match c {
        "v" => Polarisation::Vertical,
        "l" => Polarisation::Left,
        "r" => Polarisation::Right,
        _ => Polarisation::Horizontal,
    }
}

pub fn parse_satellite(text: &str) -> Vec<Tune> {
    let mut out = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() != 6 || f[0] != "S" {
            continue;
        }
        let (Ok(mhz), Ok(sr)) = (f[1].parse::<u32>(), f[3].parse::<u32>()) else {
            continue;
        };
        let dvbs2 = f[4] == "dvbs2";
        let mut t = Tune::satellite(mhz * 1000, pol_of(f[2]), sr, dvbs2);
        t.modulation = f[5].to_string();
        out.push(t);
    }
    out
}

pub fn terrestrial_uhf(t2: bool) -> Vec<Tune> {
    (21u32..=69)
        .map(|ch| Tune::terrestrial((474 + (ch - 21) * 8) * 1000, 8000, t2))
        .collect()
}

pub fn cable_europe(modulation: &str) -> Vec<Tune> {
    (0u32..)
        .map(|i| 114_000 + i * 8_000)
        .take_while(|f| *f <= 858_000)
        .map(|f| Tune::cable(f, 6900, modulation))
        .collect()
}

pub fn transponders(key: &str) -> Option<Vec<Tune>> {
    match key {
        "uhf-8mhz-dvbt" => Some(terrestrial_uhf(false)),
        "uhf-8mhz-dvbt2" => Some(terrestrial_uhf(true)),
        "cable-eu-64qam" => Some(cable_europe("64qam")),
        "cable-eu-256qam" => Some(cable_europe("256qam")),
        other => satellite_table(other).map(parse_satellite),
    }
}

pub fn family_of(key: &str) -> Option<Family> {
    PLANS.iter().find(|p| p.key == key).map(|p| p.family)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plan_has_transponders_and_none_repeat() {
        for p in PLANS {
            let t = transponders(p.key).unwrap_or_default();
            assert!(t.len() > 10, "{}", p.key);
            let mut seen = std::collections::HashSet::new();
            for x in &t {
                assert!(
                    seen.insert((x.freq_khz, x.pol)),
                    "{} repeats {:?}",
                    p.key,
                    x
                );
            }
        }
    }

    #[test]
    fn the_uhf_plan_runs_from_channel_21_to_69() {
        let t = terrestrial_uhf(false);
        assert_eq!(t.len(), 49);
        assert_eq!(t[0].freq_khz, 474_000);
        assert_eq!(t[48].freq_khz, 858_000);
    }

    #[test]
    fn satellite_lines_become_tunes() {
        let t = parse_satellite("S 10714 h 22000 dvbs qpsk\nS 11009 v 23500 dvbs2 8psk\nbad\n");
        assert_eq!(t.len(), 2);
        assert_eq!(t[1].freq_khz, 11_009_000);
        assert_eq!(t[1].pol, Some(Polarisation::Vertical));
        assert_eq!(t[1].symbol_rate, 23_500);
    }
}
