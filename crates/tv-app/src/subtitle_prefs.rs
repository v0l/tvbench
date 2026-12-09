use std::path::Path;

use serde::{Deserialize, Serialize};

pub const SIZES: [f32; 5] = [32.0, 38.0, 44.0, 52.0, 62.0];
pub const OPACITIES: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
pub const POSITIONS: [f32; 4] = [0.0, 1.0, 2.0, 3.0];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitlePrefs {
    pub size_index: usize,
    pub plate: bool,
    pub opacity_index: usize,
    pub position_index: usize,
    pub delay_tenths: i32,
}

impl Default for SubtitlePrefs {
    fn default() -> Self {
        SubtitlePrefs {
            size_index: 2,
            plate: true,
            opacity_index: 3,
            position_index: 0,
            delay_tenths: 0,
        }
    }
}

impl SubtitlePrefs {
    pub fn size(&self) -> f32 {
        SIZES[self.size_index.min(SIZES.len() - 1)]
    }

    pub fn opacity(&self) -> f32 {
        OPACITIES[self.opacity_index.min(OPACITIES.len() - 1)]
    }

    pub fn lines_from_bottom(&self) -> f32 {
        POSITIONS[self.position_index.min(POSITIONS.len() - 1)]
    }

    pub fn delay_secs(&self) -> f64 {
        self.delay_tenths as f64 / 10.0
    }

    pub fn step_size(&mut self, dir: i32) {
        self.size_index = step(self.size_index, SIZES.len(), dir);
    }

    pub fn step_opacity(&mut self, dir: i32) {
        self.opacity_index = step(self.opacity_index, OPACITIES.len(), dir);
    }

    pub fn step_position(&mut self, dir: i32) {
        self.position_index = step(self.position_index, POSITIONS.len(), dir);
    }

    pub fn step_delay(&mut self, dir: i32) {
        self.delay_tenths = (self.delay_tenths + dir).clamp(-100, 100);
    }

    pub fn toggle_plate(&mut self) {
        self.plate = !self.plate;
    }

    pub fn load(dir: &Path) -> SubtitlePrefs {
        tv_core::store::settings_json(dir, "subtitles").unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        let _ = tv_core::store::save_setting(dir, "subtitles", self);
    }
}

fn step(i: usize, len: usize, dir: i32) -> usize {
    (i as i32 + dir).clamp(0, len as i32 - 1) as usize
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Size,
    Plate,
    Opacity,
    Position,
    Delay,
}

pub const ROWS: [Row; 5] = [
    Row::Size,
    Row::Plate,
    Row::Opacity,
    Row::Position,
    Row::Delay,
];

impl Row {
    pub fn label(self) -> &'static str {
        match self {
            Row::Size => "Subtitle size",
            Row::Plate => "Subtitle plate",
            Row::Opacity => "Plate opacity",
            Row::Position => "Subtitle position",
            Row::Delay => "Subtitle delay",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Row::Size => "Left and right change the text size",
            Row::Plate => "A dark plate behind the text for bright scenes",
            Row::Opacity => "How solid the plate is",
            Row::Position => "How far above the bottom edge the text sits",
            Row::Delay => "Left and right shift the text by 0.1 s",
        }
    }
}

impl SubtitlePrefs {
    pub fn value(&self, row: Row) -> String {
        match row {
            Row::Size => format!("{} px", self.size() as u32),
            Row::Plate => if self.plate { "On" } else { "Off" }.to_string(),
            Row::Opacity => opacity_label(self.opacity_index),
            Row::Position => position_label(self.position_index).to_string(),
            Row::Delay => delay_label(self.delay_tenths),
        }
    }

    pub fn adjust(&mut self, row: Row, dir: i32) {
        match row {
            Row::Size => self.step_size(dir),
            Row::Plate => self.toggle_plate(),
            Row::Opacity => self.step_opacity(dir),
            Row::Position => self.step_position(dir),
            Row::Delay => self.step_delay(dir),
        }
    }
}

pub fn delay_label(tenths: i32) -> String {
    if tenths == 0 {
        "None".to_string()
    } else {
        format!("{:+.1} s", tenths as f64 / 10.0)
    }
}

pub fn opacity_label(i: usize) -> String {
    format!(
        "{} percent",
        (OPACITIES[i.min(OPACITIES.len() - 1)] * 100.0) as u32
    )
}

pub fn position_label(i: usize) -> &'static str {
    ["Bottom", "Slightly raised", "Raised", "High"][i.min(3)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn steps_stop_at_both_ends() {
        let mut p = SubtitlePrefs::default();
        for _ in 0..10 {
            p.step_size(1);
            p.step_opacity(-1);
            p.step_position(1);
            p.step_delay(1);
        }
        assert_eq!(p.size(), 62.0);
        assert_eq!(p.opacity(), 0.0);
        assert_eq!(p.lines_from_bottom(), 3.0);
        assert_eq!(p.delay_secs(), 1.0);
        for _ in 0..300 {
            p.step_delay(-1);
        }
        assert_eq!(p.delay_secs(), -10.0);
    }

    #[test]
    fn delay_moves_in_tenths_of_a_second() {
        let mut p = SubtitlePrefs::default();
        p.step_delay(1);
        p.step_delay(1);
        p.step_delay(1);
        assert!((p.delay_secs() - 0.3).abs() < 1e-9);
        assert_eq!(delay_label(3), "+0.3 s");
        assert_eq!(delay_label(-12), "-1.2 s");
        assert_eq!(delay_label(0), "None");
    }

    #[test]
    fn prefs_round_trip_through_the_config_dir() {
        let dir = std::env::temp_dir().join(format!("tvb-sub-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(SubtitlePrefs::load(&dir), SubtitlePrefs::default());
        let mut p = SubtitlePrefs::default();
        p.step_size(1);
        p.toggle_plate();
        p.step_delay(-1);
        p.save(&dir);
        assert_eq!(SubtitlePrefs::load(&dir), p);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_old_subtitles_file_is_imported_and_a_broken_one_gives_the_default() {
        let dir = std::env::temp_dir().join(format!("tvb-sub-old-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("subtitles.json"), "{\"plate\": false}").unwrap();
        assert!(!SubtitlePrefs::load(&dir).plate);
        assert!(dir.join("subtitles.json.imported").exists());
        let broken = std::env::temp_dir().join(format!("tvb-sub-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&broken);
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("subtitles.json"), "{ not json").unwrap();
        assert_eq!(SubtitlePrefs::load(&broken), SubtitlePrefs::default());
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(broken);
    }
}
