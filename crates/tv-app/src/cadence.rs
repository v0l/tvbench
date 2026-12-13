use std::collections::VecDeque;
use std::time::{Duration, Instant};

const QUEUE: usize = 2;

pub struct Cadence<F> {
    frame_interval: Option<Duration>,
    refresh_interval: Option<Duration>,
    last_shown: Option<Instant>,
    next_due: Option<Instant>,
    pending: VecDeque<F>,
    pub replaced: u64,
}

impl<F> Default for Cadence<F> {
    fn default() -> Self {
        Cadence {
            frame_interval: None,
            refresh_interval: None,
            last_shown: None,
            next_due: None,
            pending: VecDeque::new(),
            replaced: 0,
        }
    }
}

impl<F> Cadence<F> {
    pub fn set_frame_rate(&mut self, fps: Option<f64>) {
        self.frame_interval = fps.filter(|f| *f > 0.0).map(|f| Duration::from_secs_f64(1.0 / f));
    }

    pub fn set_refresh_hz(&mut self, hz: f32) {
        self.refresh_interval =
            (hz > 0.0).then(|| Duration::from_secs_f64(1.0 / hz as f64));
    }

    pub fn reset(&mut self) {
        self.last_shown = None;
        self.next_due = None;
        self.pending.clear();
    }

    fn hold(&self) -> Option<Duration> {
        let frame = self.frame_interval?;
        let refresh = self.refresh_interval?;
        (frame > refresh).then_some(frame)
    }

    fn due(&self, now: Instant) -> bool {
        match (self.next_due, self.refresh_interval) {
            (Some(due), Some(refresh)) => now + refresh / 2 >= due,
            _ => true,
        }
    }

    fn scheduled(&mut self, frame: Duration, now: Instant) {
        let next = self.next_due.map(|d| d + frame);
        self.next_due = Some(match next {
            Some(n) if n + frame > now => n,
            _ => now + frame,
        });
    }

    pub fn offer(&mut self, frame: Option<F>, now: Instant) -> Option<F> {
        if let Some(f) = frame {
            if self.hold().is_none() {
                self.pending.clear();
            }
            self.pending.push_back(f);
            while self.pending.len() > QUEUE {
                self.pending.pop_front();
                self.replaced += 1;
            }
        }
        self.pending.front()?;
        let due = match (self.hold(), self.last_shown) {
            (Some(_), Some(_)) => self.due(now),
            _ => true,
        };
        if !due {
            return None;
        }
        if let Some(hold) = self.hold() {
            self.scheduled(hold, now);
        }
        self.last_shown = Some(now);
        self.pending.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: f64) -> Duration {
        Duration::from_secs_f64(n / 1000.0)
    }

    fn run(fps: f64, hz: f32, delivered_at_vblanks: &[u32]) -> Vec<u32> {
        let mut c = Cadence::default();
        c.set_frame_rate(Some(fps));
        c.set_refresh_hz(hz);
        let start = Instant::now();
        let refresh = 1000.0 / hz as f64;
        let last = *delivered_at_vblanks.last().unwrap() + 8;
        let mut shown = Vec::new();
        for v in 0..=last {
            let jitter = if v % 2 == 0 { 0.4 } else { -0.4 };
            let now = start + ms(v as f64 * refresh + 3.0 + jitter);
            let frame = delivered_at_vblanks.contains(&v).then_some(v);
            if c.offer(frame, now).is_some() {
                shown.push(v);
            }
        }
        shown
    }

    fn gaps(shown: &[u32]) -> Vec<u32> {
        shown.windows(2).map(|w| w[1] - w[0]).collect()
    }

    #[test]
    fn frames_handed_over_on_the_vblank_edge_keep_an_even_two_refresh_cadence() {
        let edge = [0, 1, 4, 5, 8, 9, 12, 13, 16, 17];
        assert_eq!(gaps(&edge), vec![1, 3, 1, 3, 1, 3, 1, 3, 1]);
        let shown = run(25.0, 50.0, &edge);
        assert_eq!(gaps(&shown), vec![2; 9]);
    }

    #[test]
    fn an_even_stream_passes_through_untouched() {
        let even: Vec<u32> = (0..10).map(|i| i * 2).collect();
        assert_eq!(run(25.0, 50.0, &even), even);
    }

    #[test]
    fn a_late_frame_is_shown_at_once_and_a_gap_never_waits() {
        let late = [0, 2, 4, 9, 11];
        assert_eq!(run(25.0, 50.0, &late), vec![0, 2, 4, 9, 11]);
    }

    #[test]
    fn two_frames_handed_over_together_are_both_shown_one_hold_apart() {
        let mut c = Cadence::default();
        c.set_frame_rate(Some(25.0));
        c.set_refresh_hz(50.0);
        let t = Instant::now();
        assert_eq!(c.offer(Some(1), t), Some(1));
        assert_eq!(c.offer(Some(2), t + ms(20.0)), None);
        assert_eq!(c.offer(Some(3), t + ms(25.0)), None);
        assert_eq!(c.offer(None, t + ms(40.0)), Some(2));
        assert_eq!(c.offer(None, t + ms(60.0)), None);
        assert_eq!(c.offer(None, t + ms(80.0)), Some(3));
        assert_eq!(c.replaced, 0);
    }

    #[test]
    fn a_burst_longer_than_the_queue_keeps_the_newest_and_counts_the_rest() {
        let mut c = Cadence::default();
        c.set_frame_rate(Some(25.0));
        c.set_refresh_hz(50.0);
        let t = Instant::now();
        assert_eq!(c.offer(Some(1), t), Some(1));
        for f in 2..=5 {
            assert_eq!(c.offer(Some(f), t + ms(f as f64)), None);
        }
        assert_eq!(c.offer(None, t + ms(40.0)), Some(4));
        assert_eq!(c.replaced, 2);
    }

    #[test]
    fn without_a_refresh_or_at_one_frame_per_refresh_nothing_is_held() {
        let mut c = Cadence::default();
        c.set_frame_rate(Some(50.0));
        c.set_refresh_hz(50.0);
        let t = Instant::now();
        assert_eq!(c.offer(Some(1), t), Some(1));
        assert_eq!(c.offer(Some(2), t + ms(1.0)), Some(2));
        let mut d = Cadence::default();
        d.set_frame_rate(Some(25.0));
        assert_eq!(d.offer(Some(1), t), Some(1));
        assert_eq!(d.offer(Some(2), t + ms(1.0)), Some(2));
    }

    #[test]
    fn twenty_five_on_one_twenty_never_overflows_the_queue_over_a_long_run() {
        let mut c = Cadence::default();
        c.set_frame_rate(Some(25.0));
        c.set_refresh_hz(120.0);
        let start = Instant::now();
        let refresh = 1000.0 / 120.0;
        let mut shown = 0u32;
        let mut next_frame = 0u32;
        for v in 0..(120 * 60) {
            let now = start + ms(v as f64 * refresh + 0.3);
            let arrived = (v as f64 * refresh) >= next_frame as f64 * 40.0;
            let frame = arrived.then(|| {
                next_frame += 1;
                next_frame
            });
            if c.offer(frame, now).is_some() {
                shown += 1;
            }
        }
        assert_eq!(c.replaced, 0);
        assert!(shown >= next_frame - 2, "{shown} shown of {next_frame}");
    }

    #[test]
    fn twenty_five_on_sixty_keeps_the_two_three_pattern_without_one_refresh_steps() {
        let edge: Vec<u32> = (0..20)
            .flat_map(|i| {
                let at = (i as f64 * 4.8).round() as u32;
                [at, at + 1]
            })
            .collect();
        let shown = run(25.0, 60.0, &edge);
        assert!(gaps(&shown).iter().all(|g| *g == 2 || *g == 3), "{shown:?}");
    }
}
