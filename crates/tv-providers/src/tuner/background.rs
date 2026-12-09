use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::Tune;
use super::book::Service;

pub const PF_REPEAT_SECS: u64 = 2;
pub const SCHEDULE_REPEAT_SECS: u64 = 10;
pub const FAR_SCHEDULE_REPEAT_SECS: u64 = 30;
pub const DWELL: Duration = Duration::from_secs(SCHEDULE_REPEAT_SECS * 6 / 5);
pub const NOW_NEXT_DWELL: Duration = Duration::from_secs(PF_REPEAT_SECS * 3 / 2);
pub const CYCLE_SECS: i64 = 3 * 3600;
const WATCHED_KEPT: usize = 24;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideState {
    #[serde(default)]
    pub visited: Vec<String>,
    #[serde(default)]
    pub last_complete: Option<i64>,
    #[serde(default)]
    pub watched: Vec<String>,
}

pub fn state_path_for(guide_path: &Path) -> PathBuf {
    let stem = guide_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    guide_path.with_file_name(format!("{stem}-state.json"))
}

impl GuideState {
    pub fn load(path: &Path) -> GuideState {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn note_watched(&mut self, key: &str) {
        self.watched.retain(|k| k != key);
        self.watched.insert(0, key.to_string());
        self.watched.truncate(WATCHED_KEPT);
    }

    pub fn fresh(&self, now: i64) -> bool {
        self.visited.is_empty()
            && self
                .last_complete
                .is_some_and(|t| now - t < CYCLE_SECS && now >= t)
    }
}

pub fn transponder_key(t: &Tune) -> String {
    format!("{}-{:?}", t.freq_khz / 1000, t.pol)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    pub tune: Tune,
    pub key: String,
}

pub fn visit_order(
    services: &[Service],
    favourites: &[String],
    watched: &[String],
    first: &[String],
) -> Vec<Visit> {
    let mut found: Vec<(Visit, (u8, usize, usize))> = Vec::new();
    for s in services.iter().filter(|s| s.playable()) {
        let Some(t) = &s.tune else { continue };
        let key = transponder_key(t);
        let rank = if let Some(i) = first.iter().position(|k| *k == s.key) {
            (0, i, 0)
        } else if let Some(i) = watched.iter().position(|k| *k == s.key) {
            (1, i, 0)
        } else if favourites.contains(&s.key) {
            (2, 0, 0)
        } else {
            (3, 0, 0)
        };
        match found.iter_mut().find(|(v, _)| v.key == key) {
            Some((_, r)) => {
                if rank < *r {
                    *r = rank;
                }
            }
            None => found.push((Visit { tune: t.clone(), key }, rank)),
        }
    }
    let size = |key: &str| {
        services
            .iter()
            .filter(|s| s.playable() && s.tune.as_ref().is_some_and(|t| transponder_key(t) == key))
            .count()
    };
    found.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| size(&b.0.key).cmp(&size(&a.0.key)))
            .then_with(|| a.0.tune.freq_khz.cmp(&b.0.tune.freq_khz))
    });
    found.into_iter().map(|(v, _)| v).collect()
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::super::book::Kind;
    use super::super::mpegts::Polarisation;
    use super::*;

    fn svc(key: &str, freq: u32, scrambled: bool) -> Service {
        Service {
            key: key.into(),
            name: key.into(),
            number: 1,
            kind: Kind::Tv,
            scrambled,
            service_id: 1,
            tune: Some(Tune::satellite(freq, Polarisation::Horizontal, 22_000, false)),
            pids: Vec::new(),
            url: None,
        }
    }

    #[test]
    fn the_dwell_comes_from_the_ten_second_schedule_repeat_with_a_fifth_to_spare() {
        assert_eq!(DWELL, Duration::from_secs(12));
        assert_eq!(NOW_NEXT_DWELL, Duration::from_secs(3));
        assert!(DWELL.as_secs() > SCHEDULE_REPEAT_SECS);
        assert!(NOW_NEXT_DWELL.as_secs() > PF_REPEAT_SECS);
    }

    #[test]
    fn watched_and_favourite_transponders_come_first_and_pay_only_ones_last() {
        let services = vec![
            svc("a", 11_000_000, false),
            svc("b", 11_100_000, false),
            svc("b2", 11_100_000, false),
            svc("c", 11_200_000, false),
            svc("d", 11_300_000, false),
            svc("pay", 11_400_000, true),
        ];
        let order = visit_order(&services, &["d".into()], &["c".into()], &[]);
        let freqs: Vec<u32> = order.iter().map(|v| v.tune.freq_khz / 1000).collect();
        assert_eq!(freqs, vec![11_200, 11_300, 11_100, 11_000]);
        let hinted = visit_order(&services, &[], &[], &["a".into()]);
        assert_eq!(hinted[0].tune.freq_khz, 11_000_000);
    }

    #[test]
    fn a_state_is_fresh_only_between_cycles_and_survives_a_save() {
        let dir = std::env::temp_dir().join(format!("tvb-gstate-{}", std::process::id()));
        let path = state_path_for(&dir.join("tuner-x-guide.json"));
        let mut s = GuideState {
            last_complete: Some(1000),
            ..GuideState::default()
        };
        assert!(s.fresh(1000 + CYCLE_SECS - 1));
        assert!(!s.fresh(1000 + CYCLE_SECS));
        s.visited.push("a".into());
        assert!(!s.fresh(1001));
        s.note_watched("k");
        s.save(&path).unwrap();
        assert_eq!(GuideState::load(&path), s);
        assert!(path.ends_with("tuner-x-guide-state.json"));
    }
}
