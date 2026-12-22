use std::path::Path;

pub const QUIET_CHOICES: [Option<(u32, u32)>; 3] = [None, Some((18, 23)), Some((22, 7))];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LivePrefs {
    pub list: bool,
    pub guide_background: bool,
    pub quiet: usize,
    pub only_idle: bool,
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
        let d = LivePrefs::default();
        let get = |name: &str| tv_core::store::settings_json::<serde_json::Value>(dir, name);
        LivePrefs {
            list: get("live_list_view")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.list),
            guide_background: get("guide_background")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.guide_background),
            quiet: get("guide_quiet")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).min(QUIET_CHOICES.len() - 1))
                .unwrap_or(d.quiet),
            only_idle: get("guide_only_idle")
                .and_then(|v| v.as_bool())
                .unwrap_or(d.only_idle),
        }
    }

    pub fn save(&self, dir: &Path) {
        let _ = tv_core::store::save_setting(dir, "live_list_view", &self.list);
        let _ = tv_core::store::save_setting(dir, "guide_background", &self.guide_background);
        let _ = tv_core::store::save_setting(dir, "guide_quiet", &self.quiet);
        let _ = tv_core::store::save_setting(dir, "guide_only_idle", &self.only_idle);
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
    fn a_saved_choice_comes_back_through_the_settings_store() {
        let dir = std::env::temp_dir().join(format!("tvb-liveprefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(LivePrefs::load(&dir), LivePrefs::default());
        let chosen = LivePrefs {
            list: true,
            guide_background: false,
            quiet: 2,
            only_idle: false,
        };
        chosen.save(&dir);
        assert_eq!(LivePrefs::load(&dir), chosen);
        let _ = std::fs::remove_dir_all(&dir);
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
