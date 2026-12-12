pub const SAMPLES: usize = 256;
pub const STALL_MS: f32 = 50.0;
const RATE_MARKS: usize = 64;
const RATE_MARK_EVERY_SECS: f64 = 0.25;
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

    pub fn clear(&mut self) {
        self.len = 0;
        self.at = 0;
    }

    pub fn last(&self) -> Option<f32> {
        (self.len > 0).then(|| self.buf[(self.at + SAMPLES - 1) % SAMPLES])
    }

    pub fn percentile(&self, p: f32) -> Option<f32> {
        if self.len == 0 {
            return None;
        }
        let mut sorted = [0.0f32; SAMPLES];
        sorted[..self.len].copy_from_slice(&self.buf[..self.len]);
        let s = &mut sorted[..self.len];
        s.sort_unstable_by(|a, b| a.total_cmp(b));
        let i = ((p.clamp(0.0, 100.0) / 100.0) * (self.len - 1) as f32).round() as usize;
        Some(s[i])
    }

    pub fn recent(&self, n: usize) -> Vec<f32> {
        let n = n.min(self.len);
        (0..n)
            .map(|k| self.buf[(self.at + SAMPLES - n + k) % SAMPLES])
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spread {
    pub p50: f32,
    pub p99: f32,
}

impl Spread {
    pub fn of(s: &Series) -> Option<Spread> {
        Some(Spread { p50: s.percentile(50.0)?, p99: s.percentile(99.0)? })
    }
}

#[derive(Clone)]
pub struct RateMeter {
    marks: [(f64, u64); RATE_MARKS],
    len: usize,
    at: usize,
    total: u64,
}

impl Default for RateMeter {
    fn default() -> Self {
        RateMeter { marks: [(0.0, 0); RATE_MARKS], len: 0, at: 0, total: 0 }
    }
}

impl RateMeter {
    pub fn set_total(&mut self, now: f64, total: u64) {
        self.total = total;
        let last = (self.len > 0).then(|| self.marks[(self.at + RATE_MARKS - 1) % RATE_MARKS]);
        if last.is_some_and(|(t, _)| now - t < RATE_MARK_EVERY_SECS) {
            return;
        }
        self.marks[self.at] = (now, total);
        self.at = (self.at + 1) % RATE_MARKS;
        self.len = (self.len + 1).min(RATE_MARKS);
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.at = 0;
    }

    pub fn per_second(&self, now: f64, window_secs: f64) -> Option<f64> {
        let mut from: Option<(f64, u64)> = None;
        for k in 0..self.len {
            let m = self.marks[(self.at + RATE_MARKS - 1 - k) % RATE_MARKS];
            if now - m.0 > window_secs + RATE_MARK_EVERY_SECS {
                break;
            }
            from = Some(m);
        }
        let (t, bytes) = from?;
        let span = now - t;
        (span >= RATE_MARK_EVERY_SECS).then(|| self.total.saturating_sub(bytes) as f64 / span)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayStats {
    pub decode_path: String,
    pub frame_interval_ms: Option<f32>,
    pub video_sent: u64,
    pub video_dropped: u64,
    pub late_sends: u64,
    pub send_gap_ms: Option<Spread>,
    pub feed_gap_ms: Option<Spread>,
    pub lead_ms: Option<Spread>,
    pub due_jumps: u64,
    pub ndl_queue: Option<u32>,
    pub ndl_queue_min: Option<u32>,
    pub ndl_queue_empty: u64,
    pub held_video: usize,
    pub audio_queue_ms: Option<f32>,
    pub sink_delay_ms: Option<f32>,
    pub underruns: u64,
    pub resample_adjust: Option<f64>,
    pub read_ahead_bytes: Option<u64>,
    pub read_ahead_dry: u64,
    pub net_total_bytes: Option<u64>,
    pub net_rate_1s: Option<f64>,
    pub net_rate_10s: Option<f64>,
    pub position_secs: f64,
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
    pub net: RateMeter,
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
                self.frame_us = self.due_steps.percentile(50.0).map(|v| v as i64);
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
        *self = FeedMeter::default();
        self.frame_us = frame_us;
        self.learned = learned;
        self.net = net;
    }

    pub fn fill(&self, s: &mut PlayStats) {
        self.fill_sends(s);
        self.fill_pump(s);
    }

    pub fn fill_sends(&self, s: &mut PlayStats) {
        s.frame_interval_ms = self.frame_us.map(|u| u as f32 / 1000.0);
        s.video_sent = self.sent;
        s.video_dropped = self.dropped;
        s.late_sends = self.late;
        s.send_gap_ms = Spread::of(&self.send_gap);
        s.lead_ms = Spread::of(&self.lead);
        s.due_jumps = self.due_jumps;
    }

    pub fn fill_pump(&self, s: &mut PlayStats) {
        s.feed_gap_ms = Spread::of(&self.feed_gap);
        s.ndl_queue = self.last_queue;
        s.ndl_queue_min = self.queue.percentile(0.0).map(|v| v as u32);
        s.ndl_queue_empty = self.queue_empty;
    }

    pub fn send_gaps(&self) -> &Series {
        &self.send_gap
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
        self.interval_ms.percentile(50.0).filter(|v| *v > 0.0).map(|v| 1000.0 / v)
    }
}

fn ms(v: Option<f32>) -> String {
    v.map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into())
}

fn spread(v: Option<Spread>) -> String {
    v.map(|s| format!("{:.1}/{:.1}", s.p50, s.p99)).unwrap_or_else(|| "-".into())
}

fn mbit(v: Option<f64>) -> String {
    v.map(|b| format!("{:.1}", b * 8.0 / 1e6)).unwrap_or_else(|| "-".into())
}

pub fn stats_lines(ui: &UiMeter, s: Option<&PlayStats>) -> Vec<String> {
    let mut out = vec![format!(
        "ui {} fps  frame {} ms  interval {} ms  stalls {}",
        ui.fps().map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into()),
        spread(Spread::of(&ui.frame_ms)),
        spread(Spread::of(&ui.interval_ms)),
        ui.stalls
    )];
    let Some(s) = s else {
        return out;
    };
    out.push(format!(
        "video {}  frame {} ms  pos {:.1} s",
        s.decode_path,
        s.frame_interval_ms.map(|v| format!("{v:.2}")).unwrap_or_else(|| "-".into()),
        s.position_secs
    ));
    out.push(format!(
        "sent {}  dropped {}  late {}  jumps {}  held {}",
        s.video_sent, s.video_dropped, s.late_sends, s.due_jumps, s.held_video
    ));
    out.push(format!(
        "send gap {} ms  feed gap {} ms  lead {} ms",
        spread(s.send_gap_ms),
        spread(s.feed_gap_ms),
        spread(s.lead_ms)
    ));
    out.push(format!(
        "ndl queue {} min {} empty {}",
        s.ndl_queue.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        s.ndl_queue_min.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        s.ndl_queue_empty
    ));
    out.push(format!(
        "audio queue {} ms  sink {} ms  underruns {}  adjust {}",
        ms(s.audio_queue_ms),
        ms(s.sink_delay_ms),
        s.underruns,
        s.resample_adjust.map(|v| format!("{v:.4}")).unwrap_or_else(|| "-".into())
    ));
    out.push(format!(
        "read ahead {} KB  dry {}  net {} / {} Mbit/s (1 s / 10 s)",
        s.read_ahead_bytes.map(|v| (v / 1024).to_string()).unwrap_or_else(|| "-".into()),
        s.read_ahead_dry,
        mbit(s.net_rate_1s),
        mbit(s.net_rate_10s)
    ));
    out
}

pub fn log_line(ui: &UiMeter, s: &PlayStats) -> String {
    format!(
        "metrics pos {:.1} ui_fps {} ui_frame {} ui_int {} stalls {} sent {} dropped {} late {} jumps {} send_gap {} feed_gap {} lead {} ndl_q {} ndl_min {} ndl_empty {} held {} aq_ms {} sink_ms {} underruns {} adjust {} ra_kb {} dry {} net_1s {} net_10s {}",
        s.position_secs,
        ui.fps().map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into()),
        spread(Spread::of(&ui.frame_ms)),
        spread(Spread::of(&ui.interval_ms)),
        ui.stalls,
        s.video_sent,
        s.video_dropped,
        s.late_sends,
        s.due_jumps,
        spread(s.send_gap_ms),
        spread(s.feed_gap_ms),
        spread(s.lead_ms),
        s.ndl_queue.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        s.ndl_queue_min.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        s.ndl_queue_empty,
        s.held_video,
        ms(s.audio_queue_ms),
        ms(s.sink_delay_ms),
        s.underruns,
        s.resample_adjust.map(|v| format!("{v:.4}")).unwrap_or_else(|| "-".into()),
        s.read_ahead_bytes.map(|v| (v / 1024).to_string()).unwrap_or_else(|| "-".into()),
        s.read_ahead_dry,
        mbit(s.net_rate_1s),
        mbit(s.net_rate_10s)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_percentiles_come_from_the_last_samples_only() {
        let mut s = Series::default();
        for v in 0..1000 {
            s.push(v as f32);
        }
        assert_eq!(s.len(), SAMPLES);
        assert_eq!(s.percentile(0.0), Some((1000 - SAMPLES) as f32));
        assert_eq!(s.percentile(100.0), Some(999.0));
        assert_eq!(s.last(), Some(999.0));
        assert_eq!(s.recent(3), vec![997.0, 998.0, 999.0]);
    }

    #[test]
    fn rate_over_one_and_ten_seconds_follows_a_fake_clock() {
        let mut r = RateMeter::default();
        let mut total = 0u64;
        for tick in 0..=200 {
            let t = tick as f64 * 0.1;
            total += if t < 10.0 { 300_000 } else { 100_000 };
            r.set_total(t, total);
        }
        let one = r.per_second(20.0, 1.0).unwrap();
        let ten = r.per_second(20.0, 10.0).unwrap();
        assert!((one - 1_000_000.0).abs() < 100_000.0, "{one}");
        assert!((ten - 1_000_000.0).abs() < 150_000.0, "{ten}");
        let early = r.per_second(5.0, 1.0);
        assert!(early.is_none() || early.unwrap() > 0.0);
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
        let mut s = PlayStats::default();
        m.fill(&mut s);
        assert_eq!(s.video_sent, 10);
        assert_eq!(s.due_jumps, 1);
        assert_eq!(s.late_sends, 1);
        let gap = s.send_gap_ms.unwrap();
        assert!((gap.p50 - 41.7).abs() < 0.1, "{gap:?}");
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
    fn the_lines_name_every_measure_the_issue_asks_for() {
        let mut u = UiMeter::default();
        u.frame(5.0, 33.0);
        let s = PlayStats { decode_path: "presented hevc 3840x1604".into(), ..PlayStats::default() };
        let text = stats_lines(&u, Some(&s)).join("\n");
        for word in ["fps", "frame", "sent", "dropped", "late", "lead", "ndl queue", "audio queue", "underruns", "read ahead", "net", "presented hevc"] {
            assert!(text.contains(word), "{word} missing from {text}");
        }
        let line = log_line(&u, &s);
        assert!(line.starts_with("metrics pos "), "{line}");
    }
}
