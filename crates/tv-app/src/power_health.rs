use std::path::{Path, PathBuf};

use tv_core::power::{History, Notice, Sample};

pub struct PowerHealth {
    sys: PathBuf,
    history_file: Option<PathBuf>,
    boot_id: String,
    since_poll: f32,
    dropped: bool,
    pub sample: Sample,
    pub history: History,
}

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn throttled_file(sys: &Path) -> Option<PathBuf> {
    let platform = sys.join("devices/platform");
    for soc in std::fs::read_dir(&platform).ok()?.flatten() {
        if !soc.file_name().to_string_lossy().starts_with("soc") {
            continue;
        }
        for child in std::fs::read_dir(soc.path()).ok()?.flatten() {
            let f = child.path().join("get_throttled");
            if f.is_file() {
                return Some(f);
            }
        }
    }
    None
}

pub fn read_sample(sys: &Path) -> Sample {
    let throttled = throttled_file(sys)
        .and_then(|f| read(&f))
        .and_then(|t| tv_core::power::parse_throttled(&t));
    let mut alarm = None;
    if let Ok(rd) = std::fs::read_dir(sys.join("class/hwmon")) {
        for e in rd.flatten() {
            if read(&e.path().join("name")).is_some_and(|n| n.trim() == "rpi_volt") {
                alarm = read(&e.path().join("in0_lcrit_alarm"))
                    .and_then(|a| tv_core::power::parse_alarm(&a));
            }
        }
    }
    Sample { throttled, alarm }
}

impl PowerHealth {
    pub fn new(sys: PathBuf, history_file: Option<PathBuf>, boot_id: String) -> PowerHealth {
        let history = history_file
            .as_deref()
            .and_then(read)
            .map(|t| History::parse(&t))
            .unwrap_or_default();
        let info = crate::diag::SystemInfo::read(
            history_file.as_deref().and_then(Path::parent),
            None,
            &sys.join("class/hwmon"),
        );
        PowerHealth {
            dropped: info.previous.as_deref() == Some("unclean") && info.undervoltage_events > 0,
            sys,
            history_file,
            boot_id,
            since_poll: tv_core::power::DRIVER_POLL_SECS,
            sample: Sample::default(),
            history,
        }
    }

    pub fn system() -> PowerHealth {
        let boot_id = read(Path::new("/proc/sys/kernel/random/boot_id"))
            .map(|b| b.trim().to_string())
            .unwrap_or_else(|| "unknown".into());
        PowerHealth::new(
            PathBuf::from("/sys"),
            crate::diag::diag_dir().map(|d| d.join("power-boots.txt")),
            boot_id,
        )
    }

    pub fn step(&mut self, dt: f32) -> Option<&'static str> {
        self.since_poll += dt;
        if self.since_poll < tv_core::power::DRIVER_POLL_SECS {
            return None;
        }
        self.since_poll = 0.0;
        self.sample = read_sample(&self.sys);
        if !self.sample.readable() {
            return None;
        }
        let before = self.history.clone();
        let notice =
            tv_core::power::note(&mut self.history, &self.boot_id, self.sample, self.dropped);
        if self.history != before
            && let Some(f) = &self.history_file
        {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(f, self.history.text()) {
                log::warn!("power history {}: {e}", f.display());
            }
        }
        match notice {
            Notice::Toast(text) => {
                log::warn!("power notice: {text} {:?}", self.sample);
                Some(text)
            }
            Notice::None => None,
        }
    }

    pub fn status(&self) -> (String, String) {
        tv_core::power::status(self.sample, &self.history)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pi5(root: &Path, alarm: &str, throttled: Option<&str>) {
        let hw = root.join("class/hwmon/hwmon4");
        std::fs::create_dir_all(&hw).unwrap();
        std::fs::write(hw.join("name"), "rpi_volt\n").unwrap();
        std::fs::write(hw.join("in0_lcrit_alarm"), alarm).unwrap();
        let other = root.join("class/hwmon/hwmon0");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("name"), "cpu_thermal\n").unwrap();
        if let Some(t) = throttled {
            let fw = root.join("devices/platform/soc@107c000000/soc@107c000000:firmware");
            std::fs::create_dir_all(&fw).unwrap();
            std::fs::write(fw.join("get_throttled"), t).unwrap();
        }
    }

    #[test]
    fn the_pi_5_hwmon_alarm_is_read_without_a_throttled_file() {
        let dir = tempfile::tempdir().unwrap();
        pi5(dir.path(), "1\n", None);
        let s = read_sample(dir.path());
        assert_eq!(s.alarm, Some(true));
        assert_eq!(s.throttled, None);
        pi5(dir.path(), "0\n", Some("50005\n"));
        let s = read_sample(dir.path());
        assert_eq!(s.throttled, Some(0x50005));
        assert!(s.weak_now());
    }

    #[test]
    fn a_weak_supply_toasts_once_and_is_written_to_the_history_file() {
        let dir = tempfile::tempdir().unwrap();
        pi5(dir.path(), "1\n", None);
        let file = dir.path().join("diag/power-boots.txt");
        let mut p = PowerHealth::new(dir.path().to_path_buf(), Some(file.clone()), "b1".into());
        assert_eq!(p.step(0.0), Some(tv_core::power::WEAK_SUPPLY));
        assert_eq!(p.step(0.5), None);
        assert_eq!(p.step(tv_core::power::DRIVER_POLL_SECS), None);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "boot=b1 weak=1 told=1 told_drop=0\n"
        );
        let mut again = PowerHealth::new(dir.path().to_path_buf(), Some(file.clone()), "b1".into());
        assert_eq!(again.step(0.0), None);
        assert_eq!(again.status().0, "Too weak now");
    }

    #[test]
    fn a_start_after_a_power_drop_says_so_once() {
        for (previous, events, want) in [
            ("unclean", 2, Some(tv_core::power::POWER_DROP)),
            ("unclean", 0, None),
            ("clean", 2, None),
        ] {
            let dir = tempfile::tempdir().unwrap();
            pi5(dir.path(), "0\n", None);
            let diag = dir.path().join("diag");
            std::fs::create_dir_all(&diag).unwrap();
            std::fs::write(
                diag.join("state.env"),
                format!("previous={previous}\nundervoltage_events={events}\n"),
            )
            .unwrap();
            let file = diag.join("power-boots.txt");
            let start =
                || PowerHealth::new(dir.path().to_path_buf(), Some(file.clone()), "b1".into());
            assert_eq!(start().step(0.0), want, "{previous} {events}");
            assert_eq!(start().step(0.0), None);
        }
    }

    #[test]
    fn a_box_without_the_files_stays_quiet_and_says_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = PowerHealth::new(dir.path().to_path_buf(), None, "b1".into());
        assert_eq!(p.step(10.0), None);
        assert_eq!(p.status().0, "Unknown");
    }
}
