use lumina_video_core::present_meter::wait_stats;

const WINDOW: usize = 120;

#[derive(Default)]
pub struct FrameLog {
    waits: Vec<f32>,
    intervals: Vec<f32>,
    total: u64,
}

impl FrameLog {
    pub fn note(&mut self, waited_ms: f32, interval_ms: f32) -> Option<String> {
        self.waits.push(waited_ms);
        self.intervals.push(interval_ms);
        self.total += 1;
        if self.waits.len() < WINDOW {
            return None;
        }
        let w = wait_stats(&self.waits);
        let i = wait_stats(&self.intervals);
        self.waits.clear();
        self.intervals.clear();
        Some(format!(
            "frames {}: interval median {:.1} ms p95 {:.1} ms ({:.0} fps), display wait median {:.1} ms p95 {:.1} ms",
            self.total,
            i.median_ms,
            i.p95_ms,
            1000.0 / i.median_ms.max(0.1),
            w.median_ms,
            w.p95_ms
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_comes_every_window_of_frames() {
        let mut log = FrameLog::default();
        for _ in 0..WINDOW - 1 {
            assert!(log.note(2.0, 16.7).is_none());
        }
        let line = log.note(2.0, 16.7).unwrap();
        assert!(line.contains("60 fps"));
        assert!(log.note(2.0, 16.7).is_none());
    }
}
