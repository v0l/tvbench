use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

const FILE: &str = "live.json";

pub const QUIET_CHOICES: [Option<(u32, u32)>; 3] = [None, Some((18, 23)), Some((22, 7))];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LivePrefs {
    #[serde(default)]
    pub list: bool,
    #[serde(default = "on")]
    pub guide_background: bool,
    #[serde(default)]
    pub quiet: usize,
    #[serde(default = "on")]
    pub only_idle: bool,
}

fn on() -> bool {
    true
}

impl Default for LivePrefs {
    fn default() -> Self {
        LivePrefs {
            list: false,
            guide_background: true,
            quiet: 0,
            only_idle: true,
        }
    }
}

impl LivePrefs {
    pub fn load(dir: &Path) -> LivePrefs {
        fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        let _ = fs::create_dir_all(dir);
        if let Ok(t) = serde_json::to_string(self) {
            let path = dir.join(FILE);
            let tmp = path.with_extension("tmp");
            if fs::write(&tmp, t).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn in_quiet_hours(&self, hour: u32) -> bool {
        match QUIET_CHOICES.get(self.quiet).copied().flatten() {
            None => false,
            Some((from, to)) if from < to => hour >= from && hour < to,
            Some((from, to)) => hour >= from || hour < to,
        }
    }

    pub fn quiet_label(&self) -> String {
        match QUIET_CHOICES.get(self.quiet).copied().flatten() {
            None => "Off".to_string(),
            Some((a, b)) => format!("{a:02}:00 to {b:02}:00"),
        }
    }

    pub fn cycle_quiet(&mut self) {
        self.quiet = (self.quiet + 1) % QUIET_CHOICES.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_on_for_the_guide_and_the_grid_view() {
        let p = LivePrefs::default();
        assert!(p.guide_background && p.only_idle && !p.list && p.quiet == 0);
    }

    #[test]
    fn a_saved_choice_comes_back_and_a_broken_file_gives_the_default() {
        let dir = std::env::temp_dir().join(format!("tvb-liveprefs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let chosen = LivePrefs {
            list: true,
            guide_background: false,
            quiet: 2,
            only_idle: false,
        };
        chosen.save(&dir);
        assert_eq!(LivePrefs::load(&dir), chosen);
        fs::write(dir.join(FILE), "{nope").unwrap();
        assert_eq!(LivePrefs::load(&dir), LivePrefs::default());
        assert_eq!(LivePrefs::load(&dir.join("missing")), LivePrefs::default());
    }

    #[test]
    fn quiet_hours_wrap_past_midnight() {
        let mut p = LivePrefs::default();
        assert!(!p.in_quiet_hours(3));
        p.quiet = 2;
        assert!(p.in_quiet_hours(23) && p.in_quiet_hours(3) && !p.in_quiet_hours(12));
        p.quiet = 1;
        assert!(p.in_quiet_hours(19) && !p.in_quiet_hours(3));
        assert_eq!(p.quiet_label(), "18:00 to 23:00");
    }
}
