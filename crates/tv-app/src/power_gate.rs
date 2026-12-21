use std::path::{Path, PathBuf};
#[cfg(feature = "os")]
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const REFRESH: Duration = Duration::from_secs(30);

pub trait PowerSource: Send + Sync {
    fn on_battery(&self) -> bool;
    fn metered(&self) -> bool;
}

pub struct NoPowerInfo;

impl PowerSource for NoPowerInfo {
    fn on_battery(&self) -> bool {
        false
    }
    fn metered(&self) -> bool {
        false
    }
}

pub struct SystemPower {
    sys: PathBuf,
    #[cfg(feature = "os")]
    metered_probe: PathBuf,
}

impl SystemPower {
    pub fn new() -> SystemPower {
        #[cfg(feature = "os")]
        return SystemPower::at("/sys", "nmcli");
        #[cfg(not(feature = "os"))]
        SystemPower::at("/sys", "")
    }

    pub fn at(sys: impl Into<PathBuf>, metered_probe: impl Into<PathBuf>) -> SystemPower {
        #[cfg(not(feature = "os"))]
        drop(metered_probe.into());
        SystemPower {
            sys: sys.into(),
            #[cfg(feature = "os")]
            metered_probe: metered_probe.into(),
        }
    }

    fn read(path: &Path) -> Option<String> {
        std::fs::read_to_string(path)
            .ok()
            .map(|s| s.trim().to_string())
    }
}

impl Default for SystemPower {
    fn default() -> Self {
        SystemPower::new()
    }
}

impl PowerSource for SystemPower {
    fn on_battery(&self) -> bool {
        let Ok(rd) = std::fs::read_dir(self.sys.join("class/power_supply")) else {
            return false;
        };
        let mut has_battery = false;
        let mut discharging = false;
        let mut mains_online = false;
        for e in rd.flatten() {
            let p = e.path();
            if Self::read(&p.join("scope")).as_deref() == Some("Device") {
                continue;
            }
            match Self::read(&p.join("type")).as_deref() {
                Some("Battery")
                    if Self::read(&p.join("status")).as_deref() == Some("Discharging") =>
                {
                    has_battery = true;
                    discharging = true;
                }
                Some("Battery") => has_battery = true,
                Some("Mains") | Some("USB")
                    if Self::read(&p.join("online")).as_deref() == Some("1") =>
                {
                    mains_online = true;
                }
                _ => {}
            }
        }
        has_battery && discharging && !mains_online
    }

    #[cfg(not(feature = "os"))]
    fn metered(&self) -> bool {
        false
    }

    #[cfg(feature = "os")]
    fn metered(&self) -> bool {
        let Ok(out) = Command::new(&self.metered_probe)
            .args(["-t", "-f", "GENERAL.METERED", "device", "show"])
            .output()
        else {
            return false;
        };
        if !out.status.success() {
            return false;
        }
        String::from_utf8_lossy(&out.stdout).lines().any(|l| {
            let v = l.rsplit(':').next().unwrap_or("").trim();
            v.starts_with("yes")
        })
    }
}

pub struct Cached<P: PowerSource> {
    inner: P,
    state: Mutex<Option<(Instant, bool, bool)>>,
}

impl<P: PowerSource> Cached<P> {
    pub fn new(inner: P) -> Cached<P> {
        Cached {
            inner,
            state: Mutex::new(None),
        }
    }

    fn read(&self) -> (bool, bool) {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, b, m)) = *g
            && at.elapsed() < REFRESH
        {
            return (b, m);
        }
        let (b, m) = (self.inner.on_battery(), self.inner.metered());
        *g = Some((Instant::now(), b, m));
        (b, m)
    }
}

impl<P: PowerSource> PowerSource for Cached<P> {
    fn on_battery(&self) -> bool {
        self.read().0
    }
    fn metered(&self) -> bool {
        self.read().1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supply(root: &Path, name: &str, kind: &str, key: &str, val: &str) {
        let d = root.join("class/power_supply").join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("type"), kind).unwrap();
        std::fs::write(d.join(key), val).unwrap();
    }

    #[test]
    fn a_discharging_battery_with_no_mains_is_on_battery() {
        let t = tempfile::tempdir().unwrap();
        supply(t.path(), "BAT0", "Battery\n", "status", "Discharging\n");
        supply(t.path(), "AC", "Mains\n", "online", "0\n");
        assert!(SystemPower::at(t.path(), "/nonexistent").on_battery());
    }

    #[test]
    fn mains_online_or_no_battery_is_not_on_battery() {
        let t = tempfile::tempdir().unwrap();
        supply(t.path(), "BAT0", "Battery\n", "status", "Discharging\n");
        supply(t.path(), "AC", "Mains\n", "online", "1\n");
        assert!(!SystemPower::at(t.path(), "/nonexistent").on_battery());
        let none = tempfile::tempdir().unwrap();
        assert!(!SystemPower::at(none.path(), "/nonexistent").on_battery());
    }

    #[cfg(feature = "os")]
    #[test]
    fn a_discharging_peripheral_battery_is_not_on_battery() {
        let t = tempfile::tempdir().unwrap();
        supply(
            t.path(),
            "hidpp_battery_0",
            "Battery\n",
            "status",
            "Discharging\n",
        );
        std::fs::write(
            t.path().join("class/power_supply/hidpp_battery_0/scope"),
            "Device\n",
        )
        .unwrap();
        assert!(!SystemPower::at(t.path(), "/nonexistent").on_battery());
    }

    #[test]
    fn a_missing_nmcli_is_never_metered() {
        assert!(!SystemPower::at("/nonexistent", "/nonexistent/nmcli").metered());
    }

    #[cfg(feature = "os")]
    #[test]
    fn nmcli_saying_yes_or_guess_yes_is_metered() {
        let t = tempfile::tempdir().unwrap();
        let script = t.path().join("nmcli");
        std::fs::write(
            &script,
            "#!/bin/sh\necho 'GENERAL.METERED:guess-no'\necho 'GENERAL.METERED:yes (guessed)'\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(SystemPower::at("/nonexistent", &script).metered());
        std::fs::write(&script, "#!/bin/sh\necho 'GENERAL.METERED:no'\n").unwrap();
        assert!(!SystemPower::at("/nonexistent", &script).metered());
    }
}
