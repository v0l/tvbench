use crate::audio_health::ByteRate;
use crate::frame_pump::{WaitStats, wait_stats};
use crate::player::PipelineReading;

pub const SAMPLES: usize = 256;
pub const STALL_MS: f32 = 50.0;
const LEARN_STEPS: usize = 8;

#[derive(Clone)]
pub struct Series {
    buf: [f32; SAMPLES],
    len: usize,
    at: usize,
}

impl Default for Series {
    fn default() -> Self {
        Series { buf: [0.0; SAMPLES], len: 0, at: 0 }
    }
}

impl Series {
    pub fn push(&mut self, v: f32) {
        self.buf[self.at] = v;
        self.at = (self.at + 1) % SAMPLES;
        self.len = (self.len + 1).min(SAMPLES);
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn stats(&self) -> Option<WaitStats> {
        (self.len > 0).then(|| wait_stats(&self.buf[..self.len]))
    }

    pub fn min(&self) -> Option<f32> {
        self.buf[..self.len].iter().copied().reduce(f32::min)
    }

    pub fn recent(&self, n: usize) -> Vec<f32> {
        let n = n.min(self.len);
        (0..n)
            .map(|k| self.buf[(self.at + SAMPLES - n + k) % SAMPLES])
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedReading {
    pub sent: u64,
    pub send_gap_ms: Option<WaitStats>,
    pub feed_gap_ms: Option<WaitStats>,
    pub lead_ms: Option<WaitStats>,
    pub due_jumps: u64,
    pub frame_interval_ms: Option<f32>,
    pub ndl_queue: Option<u32>,
    pub ndl_queue_min: Option<u32>,
    pub ndl_queue_empty: u64,
    pub held_video: usize,
    pub sink_delay_ms: Option<f32>,
    pub resample_adjust: Option<f64>,
    pub read_ahead_kb: Option<u64>,
    pub read_ahead_dry: u64,
    pub net_last_second_kb_s: Option<u32>,
    pub position_secs: f64,
    pub recent_send_gaps_ms: Vec<f32>,
    pub recent_send_leads_ms: Vec<f32>,
}

#[derive(Clone, Default)]
pub struct FeedMeter {
    pub sent: u64,
    pub dropped: u64,
    pub late: u64,
    pub due_jumps: u64,
    pub queue_empty: u64,
    send_gap: Series,
    feed_gap: Series,
    lead: Series,
    queue: Series,
    last_send: Option<f64>,
    last_feed: Option<f64>,
    last_due: Option<i64>,
    due_steps: Series,
    learned: bool,
    frame_us: Option<i64>,
    pub last_queue: Option<u32>,
    pub net: ByteRate,
    net_total: Option<u64>,
}

impl FeedMeter {
    pub fn set_frame_interval_us(&mut self, us: Option<i64>) {
        self.frame_us = us.filter(|v| *v > 0);
        self.learned = false;
    }

    pub fn frame_interval_us(&self) -> Option<i64> {
        self.frame_us
    }

    pub fn feed(&mut self, now: f64) {
        if let Some(t) = self.last_feed {
            self.feed_gap.push(((now - t) * 1000.0) as f32);
        }
        self.last_feed = Some(now);
    }

    pub fn read_total(&mut self, now: f64, total: u64) {
        let delta = self.net_total.map(|t| total.saturating_sub(t)).unwrap_or(0);
        self.net_total = Some(total);
        self.net.add(now.max(0.0) as u64, delta);
    }

    pub fn sent(&mut self, now: f64, due_us: i64, clock_us: Option<i64>) {
        self.sent += 1;
        if let Some(t) = self.last_send {
            self.send_gap.push(((now - t) * 1000.0) as f32);
        }
        self.last_send = Some(now);
        if let Some(c) = clock_us {
            let lead = (due_us - c) as f32 / 1000.0;
            self.lead.push(lead);
            if lead < 0.0 {
                self.late += 1;
            }
        }
        if let Some(prev) = self.last_due {
            let step = due_us - prev;
            if step > 0 {
                self.due_steps.push(step as f32);
            }
            if (self.frame_us.is_none() || self.learned) && self.due_steps.len() >= LEARN_STEPS {
                self.frame_us = self.due_steps.stats().map(|s| s.median_ms as i64);
                self.learned = true;
            }
            if let Some(frame) = self.frame_us
                && step > frame * 3 / 2
            {
                self.due_jumps += 1;
            }
        }
        self.last_due = Some(due_us);
    }

    pub fn dropped(&mut self) {
        self.dropped += 1;
    }

    pub fn queue(&mut self, len: Option<u32>) {
        self.last_queue = len;
        if let Some(n) = len {
            self.queue.push(n as f32);
            if n == 0 {
                self.queue_empty += 1;
            }
        }
    }

    pub fn restart(&mut self) {
        let frame_us = self.frame_us;
        let learned = self.learned;
        let net = self.net.clone();
        let net_total = self.net_total;
        *self = FeedMeter::default();
        self.frame_us = frame_us;
        self.learned = learned;
        self.net = net;
        self.net_total = net_total;
    }

    pub fn fill_sends(&self, r: &mut PipelineReading) {
        r.dropped_frames = Some(r.dropped_frames.unwrap_or(0) + self.dropped);
        r.late_frames = Some(r.late_frames.unwrap_or(0) + self.late);
        let f = r.feed.get_or_insert_with(FeedReading::default);
        f.sent += self.sent;
        f.send_gap_ms = self.send_gap.stats().or(f.send_gap_ms);
        f.lead_ms = self.lead.stats().or(f.lead_ms);
        f.recent_send_gaps_ms = self.send_gap.recent(SAMPLES);
        f.recent_send_leads_ms = self.lead.recent(SAMPLES);
        f.due_jumps += self.due_jumps;
        f.frame_interval_ms = self.frame_us.map(|u| u as f32 / 1000.0).or(f.frame_interval_ms);
    }

    pub fn fill_pump(&self, r: &mut PipelineReading, now: f64) {
        let f = r.feed.get_or_insert_with(FeedReading::default);
        f.feed_gap_ms = self.feed_gap.stats();
        f.ndl_queue = self.last_queue;
        f.ndl_queue_min = self.queue.min().map(|v| v as u32);
        f.ndl_queue_empty = self.queue_empty;
        f.net_last_second_kb_s = self.net.last_second_kb_s(now.max(0.0) as u64);
        r.average_bitrate = self.net.mean_kb_s().map(|kb| kb as u64 * 1000);
    }

    pub fn send_gaps(&self) -> &Series {
        &self.send_gap
    }
}

pub const SHOWN_WINDOW_SECS: f64 = 10.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShownReading {
    pub shown_fps: f32,
    pub interval_p50_ms: f32,
    pub interval_p95_ms: f32,
    pub interval_max_ms: f32,
    pub shown: u64,
    pub decoded: u64,
    pub unseen: u64,
    pub held: u64,
    pub source_fps: Option<f32>,
    pub refresh_hz: Option<f32>,
}

#[derive(Clone, Default)]
pub struct VideoPresentMeter {
    last_serial: Option<u64>,
    last_at: Option<f64>,
    intervals: std::collections::VecDeque<(f64, f32)>,
    pub shown: u64,
    pub unseen: u64,
    pub held: u64,
    source_fps: Option<f32>,
    refresh_hz: Option<f32>,
}

impl VideoPresentMeter {
    pub fn set_source_fps(&mut self, fps: Option<f32>) {
        self.source_fps = fps.filter(|f| *f > 1.0);
    }

    pub fn set_refresh_hz(&mut self, hz: f32) {
        self.refresh_hz = Some(hz).filter(|h| *h > 1.0);
    }

    pub fn reset(&mut self) {
        let (source_fps, refresh_hz) = (self.source_fps, self.refresh_hz);
        *self = VideoPresentMeter { source_fps, refresh_hz, ..Default::default() };
    }

    pub fn drawn(&mut self, serial: u64, now: f64) {
        if self.last_serial == Some(serial) {
            return;
        }
        if let Some(prev) = self.last_serial {
            self.unseen += serial.saturating_sub(prev).saturating_sub(1);
        }
        if let Some(t) = self.last_at {
            let ms = ((now - t) * 1000.0) as f32;
            if let Some(src) = self.source_fps
                && ms > 1500.0 / src
            {
                self.held += 1;
            }
            self.intervals.push_back((now, ms));
        }
        while self.intervals.front().is_some_and(|(t, _)| now - t > SHOWN_WINDOW_SECS) {
            self.intervals.pop_front();
        }
        self.shown += 1;
        self.last_serial = Some(serial);
        self.last_at = Some(now);
    }

    pub fn reading(&self, decoded: u64) -> Option<ShownReading> {
        if self.shown == 0 {
            return None;
        }
        let ms: Vec<f32> = self.intervals.iter().map(|(_, v)| *v).collect();
        let stats = (!ms.is_empty()).then(|| wait_stats(&ms));
        let span: f64 = ms.iter().map(|v| *v as f64).sum::<f64>() / 1000.0;
        Some(ShownReading {
            shown_fps: if span > 0.0 { ms.len() as f32 / span as f32 } else { 0.0 },
            interval_p50_ms: stats.map(|s| s.median_ms).unwrap_or(0.0),
            interval_p95_ms: stats.map(|s| s.p95_ms).unwrap_or(0.0),
            interval_max_ms: ms.iter().copied().fold(0.0, f32::max),
            shown: self.shown,
            decoded,
            unseen: self.unseen,
            held: self.held,
            source_fps: self.source_fps,
            refresh_hz: self.refresh_hz,
        })
    }
}

#[derive(Clone, Default)]
pub struct UiMeter {
    pub frame_ms: Series,
    pub interval_ms: Series,
    pub stalls: u64,
}

impl UiMeter {
    pub fn frame(&mut self, work_ms: f32, interval_ms: f32) {
        self.frame_ms.push(work_ms);
        self.interval_ms.push(interval_ms);
        if interval_ms > STALL_MS {
            self.stalls += 1;
        }
    }

    pub fn fps(&self) -> Option<f32> {
        self.interval_ms.stats().map(|s| s.median_ms).filter(|v| *v > 0.0).map(|v| 1000.0 / v)
    }
}

fn dash<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
}

fn spread(v: Option<WaitStats>) -> String {
    v.map(|s| format!("{:.1}/{:.1}", s.median_ms, s.p99_ms)).unwrap_or_else(|| "-".into())
}

fn mbit_kb(v: Option<u32>) -> String {
    v.map(|kb| format!("{:.1}", kb as f64 * 8.0 / 1000.0)).unwrap_or_else(|| "-".into())
}

fn decode_path(r: &PipelineReading) -> String {
    match (&r.presented, &r.decoder) {
        (Some(p), _) => format!("{} {} {}x{}", p.backend, p.video_codec, p.size.0, p.size.1),
        (None, Some(d)) => d.element.clone(),
        _ => "-".into(),
    }
}

pub fn stats_lines(ui: &UiMeter, r: Option<&PipelineReading>) -> Vec<String> {
    let mut out = vec![format!(
        "ui {} fps  frame {} ms  interval {} ms  stalls {}",
        ui.fps().map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into()),
        spread(ui.frame_ms.stats()),
        spread(ui.interval_ms.stats()),
        ui.stalls
    )];
    let Some(r) = r else {
        return out;
    };
    let health = r.audio_health.clone().unwrap_or_default();
    out.push(format!(
        "video {}  pos {:.1} s",
        decode_path(r),
        r.feed.as_ref().map(|f| f.position_secs).unwrap_or(0.0)
    ));
    if let Some(s) = r.shown {
        out.extend(shown_lines(&s, r));
    }
    if let Some(f) = r.feed.as_ref().filter(|f| f.sent > 0) {
        out.push(format!(
            "sent {}  dropped {}  late {}  jumps {}  held {}",
            f.sent,
            dash(r.dropped_frames),
            dash(r.late_frames),
            f.due_jumps,
            f.held_video
        ));
        out.push(format!(
            "send gap {} ms  feed gap {} ms  lead {} ms",
            spread(f.send_gap_ms),
            spread(f.feed_gap_ms),
            spread(f.lead_ms)
        ));
        out.push(format!(
            "ndl queue {} min {} empty {}",
            dash(f.ndl_queue),
            dash(f.ndl_queue_min),
            f.ndl_queue_empty
        ));
    }
    let f = r.feed.clone().unwrap_or_default();
    let audio: Vec<String> = [
        health.buffer_ms.map(|v| format!("buffer {v} ms")),
        f.sink_delay_ms.map(|v| format!("sink {v:.0} ms")),
        health.underruns.map(|v| format!("underruns {v}")),
        f.resample_adjust.map(|v| format!("adjust {v:.4}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !audio.is_empty() {
        out.push(format!("audio {}", audio.join("  ")));
    }
    if f.read_ahead_kb.is_some() {
        out.push(format!(
            "read ahead {} KB ({} percent)  dry {}  net {} / {} Mbit/s (1 s / 10 s)",
            dash(f.read_ahead_kb),
            dash(r.buffer_percent),
            f.read_ahead_dry,
            mbit_kb(f.net_last_second_kb_s),
            mbit_kb(r.average_bitrate.map(|b| (b / 1000) as u32))
        ));
    }
    out
}

fn shown_lines(s: &ShownReading, r: &PipelineReading) -> Vec<String> {
    let rate = |v: Option<f32>| v.map(|v| format!("{v:.2}")).unwrap_or_else(|| "?".into());
    vec![
        format!(
            "shown {:.1} fps  source {} fps  display {} Hz",
            s.shown_fps,
            rate(s.source_fps),
            rate(s.refresh_hz)
        ),
        format!(
            "shown interval {:.1}/{:.1}/{:.1} ms (p50 p95 max, 10 s)",
            s.interval_p50_ms, s.interval_p95_ms, s.interval_max_ms
        ),
        format!(
            "decoded {}  shown {}  unseen {}  dropped {}  late {}  held {}",
            s.decoded,
            s.shown,
            s.unseen,
            r.dropped_frames.unwrap_or(0),
            r.late_frames.unwrap_or(0),
            s.held
        ),
    ]
}

fn shown_log(r: &PipelineReading) -> String {
    match r.shown {
        Some(s) => format!(
            "shown_fps {:.1} shown_int {:.1}/{:.1}/{:.1} decoded {} shown {} unseen {} vheld {} src_fps {} hz {} ",
            s.shown_fps,
            s.interval_p50_ms,
            s.interval_p95_ms,
            s.interval_max_ms,
            s.decoded,
            s.shown,
            s.unseen,
            s.held,
            dash(s.source_fps),
            dash(s.refresh_hz)
        ),
        None => String::new(),
    }
}

pub fn log_line(ui: &UiMeter, r: &PipelineReading) -> String {
    let f = r.feed.clone().unwrap_or_default();
    let health = r.audio_health.clone().unwrap_or_default();
    format!(
        "metrics pos {:.1} {}ui_fps {} ui_frame {} ui_int {} stalls {} sent {} dropped {} late {} jumps {} send_gap {} feed_gap {} lead {} ndl_q {} ndl_min {} ndl_empty {} held {} audio_ms {} sink_ms {} underruns {} adjust {} ra_kb {} ra_pct {} dry {} net_1s {} net_10s {}",
        f.position_secs,
        shown_log(r),
        ui.fps().map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into()),
        spread(ui.frame_ms.stats()),
        spread(ui.interval_ms.stats()),
        ui.stalls,
        f.sent,
        dash(r.dropped_frames),
        dash(r.late_frames),
        f.due_jumps,
        spread(f.send_gap_ms),
        spread(f.feed_gap_ms),
        spread(f.lead_ms),
        dash(f.ndl_queue),
        dash(f.ndl_queue_min),
        f.ndl_queue_empty,
        f.held_video,
        dash(health.buffer_ms),
        f.sink_delay_ms.map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into()),
        dash(health.underruns),
        f.resample_adjust.map(|v| format!("{v:.4}")).unwrap_or_else(|| "-".into()),
        dash(f.read_ahead_kb),
        dash(r.buffer_percent),
        f.read_ahead_dry,
        mbit_kb(f.net_last_second_kb_s),
        mbit_kb(r.average_bitrate.map(|b| (b / 1000) as u32))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_stats_come_from_the_last_samples_only() {
        let mut s = Series::default();
        for v in 0..1000 {
            s.push(v as f32);
        }
        assert_eq!(s.len(), SAMPLES);
        assert_eq!(s.min(), Some((1000 - SAMPLES) as f32));
        assert_eq!(s.stats().unwrap().samples, SAMPLES);
        assert_eq!(s.recent(3), vec![997.0, 998.0, 999.0]);
    }

    #[test]
    fn the_network_rate_follows_a_fake_clock_through_the_shared_byte_rate() {
        let mut m = FeedMeter::default();
        let mut total = 0u64;
        for tick in 0..=200 {
            let t = tick as f64 * 0.1;
            total += if t < 10.0 { 300_000 } else { 100_000 };
            m.read_total(t, total);
        }
        let mut r = PipelineReading::default();
        m.fill_pump(&mut r, 20.0);
        assert_eq!(r.feed.as_ref().unwrap().net_last_second_kb_s, Some(8000));
        let ten = r.average_bitrate.unwrap();
        assert!((ten as f64 - 8_000_000.0).abs() < 1_000_000.0, "{ten}");
    }

    #[test]
    fn the_feed_meter_counts_late_sends_jumps_and_gaps() {
        let mut m = FeedMeter::default();
        m.set_frame_interval_us(Some(41_708));
        let mut clock = 0i64;
        for i in 0..10 {
            let due = i * 41_708 + if i == 6 { 41_708 } else { 0 };
            m.sent(i as f64 * 0.041708, due, Some(clock));
            clock = due + if i == 4 { 60_000 } else { -50_000 };
        }
        let mut r = PipelineReading::default();
        m.fill_sends(&mut r);
        let f = r.feed.unwrap();
        assert_eq!(f.sent, 10);
        assert_eq!(f.due_jumps, 1);
        assert_eq!(r.late_frames, Some(1));
        let gap = f.send_gap_ms.unwrap();
        assert!((gap.median_ms - 41.7).abs() < 0.1, "{gap:?}");
    }

    #[test]
    fn the_frame_interval_is_learned_from_display_order_steps() {
        let mut m = FeedMeter::default();
        for i in 0..20 {
            m.sent(i as f64 * 0.04, i * 41_708 + if i >= 12 { 83_416 } else { 0 }, None);
        }
        assert_eq!(m.frame_interval_us(), Some(41_708));
        assert_eq!(m.due_jumps, 1);
    }

    #[test]
    fn ui_stalls_count_intervals_over_the_limit() {
        let mut u = UiMeter::default();
        for i in 0..60 {
            u.frame(8.0, if i == 30 { 120.0 } else { 16.7 });
        }
        assert_eq!(u.stalls, 1);
        assert!((u.fps().unwrap() - 59.9).abs() < 0.5);
    }

    #[test]
    fn the_present_meter_counts_unseen_and_held_frames_exactly() {
        let mut m = VideoPresentMeter::default();
        m.set_source_fps(Some(25.0));
        m.set_refresh_hz(120.0);
        let mut t = 0.0;
        let steps = [(1u64, 0.040), (2, 0.040), (3, 0.040), (5, 0.040), (6, 0.080), (7, 0.040)];
        for (serial, dt) in steps {
            t += dt;
            m.drawn(serial, t);
            m.drawn(serial, t + 0.008);
        }
        let r = m.reading(7).unwrap();
        assert_eq!(r.shown, 6);
        assert_eq!(r.unseen, 1);
        assert_eq!(r.held, 1);
        assert_eq!(r.decoded, 7);
        assert!((r.interval_max_ms - 80.0).abs() < 0.5, "{r:?}");
        assert!((r.interval_p50_ms - 40.0).abs() < 0.5, "{r:?}");
        assert_eq!(r.source_fps, Some(25.0));
        assert_eq!(r.refresh_hz, Some(120.0));
    }

    #[test]
    fn the_present_meter_forgets_intervals_older_than_ten_seconds() {
        let mut m = VideoPresentMeter::default();
        m.drawn(1, 0.0);
        m.drawn(2, 5.0);
        for i in 3..300u64 {
            m.drawn(i, 5.0 + (i - 2) as f64 * 0.04);
        }
        let r = m.reading(300).unwrap();
        assert!(r.interval_max_ms < 50.0, "{r:?}");
    }

    #[test]
    fn a_desktop_reading_draws_no_feed_rows_and_a_feed_reading_keeps_them() {
        let mut u = UiMeter::default();
        u.frame(5.0, 8.3);
        let mut r = PipelineReading::default();
        r.decoder = Some(crate::player::DecoderPick::named("hwmedia:nvidia", true));
        r.shown = Some(ShownReading { shown_fps: 25.0, shown: 9, ..Default::default() });
        let text = stats_lines(&u, Some(&r)).join("\n");
        for word in ["shown 25.0 fps", "shown interval", "unseen"] {
            assert!(text.contains(word), "{word} missing from {text}");
        }
        for word in ["send gap", "ndl queue", "jumps", "read ahead", "net ", " - "] {
            assert!(!text.contains(word), "{word} drawn on desktop: {text}");
        }
        r.feed = Some(FeedReading { sent: 4, read_ahead_kb: Some(10), ..Default::default() });
        let text = stats_lines(&u, Some(&r)).join("\n");
        for word in ["send gap", "ndl queue", "read ahead"] {
            assert!(text.contains(word), "{word} missing from {text}");
        }
    }

    #[test]
    fn the_lines_name_every_measure_the_issue_asks_for() {
        let mut u = UiMeter::default();
        u.frame(5.0, 33.0);
        let r = PipelineReading {
            feed: Some(FeedReading { sent: 1, read_ahead_kb: Some(1), sink_delay_ms: Some(5.0), ..Default::default() }),
            audio_health: Some(crate::audio_health::AudioHealth {
                buffer_ms: Some(10),
                underruns: Some(0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let text = stats_lines(&u, Some(&r)).join("\n");
        for word in ["fps", "frame", "sent", "dropped", "late", "lead", "ndl queue", "audio buffer", "underruns", "read ahead", "net"] {
            assert!(text.contains(word), "{word} missing from {text}");
        }
        assert!(log_line(&u, &r).starts_with("metrics pos "));
    }
}
