use std::time::{Duration, Instant};

const SECOND: Duration = Duration::from_secs(1);
const REPORT_EVERY: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SecondOffset {
    pub frames: u32,
    pub mean_ms: f64,
    pub min_ms: f64,
    pub max_ms: f64,
}

pub fn offset_ms(video_pts: Duration, audio_position: Duration) -> f64 {
    (video_pts.as_secs_f64() - audio_position.as_secs_f64()) * 1000.0
}

pub struct AvOffsetTrace {
    started: Option<Instant>,
    frames: u32,
    sum: f64,
    min: f64,
    max: f64,
    seconds: Vec<SecondOffset>,
}

impl Default for AvOffsetTrace {
    fn default() -> Self {
        AvOffsetTrace {
            started: None,
            frames: 0,
            sum: 0.0,
            min: f64::MAX,
            max: f64::MIN,
            seconds: Vec::new(),
        }
    }
}

impl AvOffsetTrace {
    pub fn note(&mut self, offset_ms: f64, now: Instant) -> Option<String> {
        let started = *self.started.get_or_insert(now);
        let mut line = None;
        if now.saturating_duration_since(started) >= SECOND {
            if self.frames > 0 {
                self.seconds.push(SecondOffset {
                    frames: self.frames,
                    mean_ms: self.sum / self.frames as f64,
                    min_ms: self.min,
                    max_ms: self.max,
                });
            }
            *self = AvOffsetTrace {
                started: Some(now),
                seconds: std::mem::take(&mut self.seconds),
                ..AvOffsetTrace::default()
            };
            if self.seconds.len() >= REPORT_EVERY {
                line = Some(report(&self.seconds));
                self.seconds.clear();
            }
        }
        self.frames += 1;
        self.sum += offset_ms;
        self.min = self.min.min(offset_ms);
        self.max = self.max.max(offset_ms);
        line
    }
}

pub fn report(seconds: &[SecondOffset]) -> String {
    let means: Vec<String> = seconds.iter().map(|s| format!("{:.0}", s.mean_ms)).collect();
    let min = seconds.iter().map(|s| s.min_ms).fold(f64::MAX, f64::min);
    let max = seconds.iter().map(|s| s.max_ms).fold(f64::MIN, f64::max);
    let frames: u32 = seconds.iter().map(|s| s.frames).sum();
    format!(
        "av-offset: audio minus video presentation per second ms [{}], min {min:.0} max {max:.0}, {frames} frames (positive: sound late)",
        means.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_shown_before_its_sound_is_a_positive_offset() {
        assert!((offset_ms(Duration::from_millis(5_100), Duration::from_millis(5_000)) - 100.0).abs() < 1e-6);
        assert!((offset_ms(Duration::from_millis(4_000), Duration::from_millis(5_000)) + 1000.0).abs() < 1e-6);
    }

    #[test]
    fn one_line_every_five_seconds_with_a_mean_per_second() {
        let mut t = AvOffsetTrace::default();
        let t0 = Instant::now();
        let mut lines = Vec::new();
        for i in 0..(25 * 11) {
            let at = t0 + Duration::from_millis(i * 40);
            let second = i / 25;
            if let Some(l) = t.note(second as f64 * 10.0 + 5.0, at) {
                lines.push(l);
            }
        }
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("[5 15 25 35 45]"), "{}", lines[0]);
        assert!(lines[0].contains("125 frames"), "{}", lines[0]);
        assert!(lines[1].contains("[55 65 75 85 95]"), "{}", lines[1]);
    }
}
