use std::collections::VecDeque;

use crate::soft_audio::{OUT_CHANNELS, OUT_RATE, Pcm, Resampler, SoftCodec, SoftDecoder};

pub const QUEUE_CAP_MS: u64 = 600;
pub const TARGET_FILL_MS: u64 = 300;
pub const VIDEO_LATE_US: i64 = 120_000;
pub const VIDEO_LEAD_US: i64 = 100_000;
pub const MAX_ADJUST: f64 = 0.005;

pub trait PcmSink: Send {
    fn name(&self) -> String;
    fn space_frames(&self) -> usize;
    fn write(&mut self, interleaved: &[f32]);
    fn delay_frames(&self) -> u64;
    fn flush(&mut self);
}

pub type SinkFactory = Box<dyn Fn() -> Result<Box<dyn PcmSink>, String> + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Submit,
    Drop,
    Wait,
}

pub fn video_gate(pts_us: i64, key: bool, clock_us: Option<i64>, skipping: bool) -> Gate {
    let Some(clock) = clock_us else {
        return Gate::Wait;
    };
    if pts_us > clock + VIDEO_LEAD_US {
        return Gate::Wait;
    }
    if pts_us < clock - VIDEO_LATE_US {
        return Gate::Drop;
    }
    if skipping && !key {
        return Gate::Drop;
    }
    Gate::Submit
}

#[derive(Default)]
pub struct DecodePacer {
    pending: std::collections::BinaryHeap<std::cmp::Reverse<i64>>,
}

impl DecodePacer {
    pub fn push(&mut self, pts_us: i64) {
        self.pending.push(std::cmp::Reverse(pts_us));
    }

    pub fn deadline(&self) -> Option<i64> {
        self.pending.peek().map(|r| r.0)
    }

    pub fn release(&mut self) {
        self.pending.pop();
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

pub fn drift_adjust(fill_frames: u64) -> f64 {
    let target = (TARGET_FILL_MS * OUT_RATE as u64 / 1000) as f64;
    let error = (fill_frames as f64 - target) / target;
    1.0 + (error * MAX_ADJUST).clamp(-MAX_ADJUST, MAX_ADJUST)
}

pub fn frames_to_us(frames: u64) -> i64 {
    (frames * 1_000_000 / OUT_RATE as u64) as i64
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioStats {
    pub decoded_frames: u64,
    pub written_frames: u64,
    pub underruns: u64,
    pub decode_errors: u64,
    pub dropped_frames: u64,
    pub adjust: f64,
    pub peak: f32,
}

pub struct AudioOut {
    decoder: SoftDecoder,
    resampler: Resampler,
    sink: Box<dyn PcmSink>,
    queue: VecDeque<f32>,
    marks: VecDeque<(u64, i64)>,
    pushed: u64,
    written: u64,
    paused: bool,
    frozen: Option<i64>,
    underrun_open: bool,
    ended: bool,
    stats: AudioStats,
    sink_name: String,
}

impl AudioOut {
    pub fn new(decoder: SoftDecoder, sink: Box<dyn PcmSink>) -> AudioOut {
        let sink_name = sink.name();
        AudioOut {
            decoder,
            resampler: Resampler::new(OUT_RATE),
            sink,
            queue: VecDeque::new(),
            marks: VecDeque::new(),
            pushed: 0,
            written: 0,
            paused: false,
            frozen: None,
            underrun_open: false,
            ended: false,
            stats: AudioStats { adjust: 1.0, ..AudioStats::default() },
            sink_name,
        }
    }

    pub fn codec(&self) -> SoftCodec {
        self.decoder.codec()
    }

    pub fn sink_name(&self) -> &str {
        &self.sink_name
    }

    pub fn description(&self) -> String {
        format!(
            "decoded by the app ({}), output {} {} Hz stereo",
            self.decoder.codec().label(),
            self.sink_name,
            OUT_RATE
        )
    }

    pub fn stats(&self) -> AudioStats {
        let mut s = self.stats.clone();
        s.decode_errors = self.decoder.errors;
        s
    }

    fn queued_frames(&self) -> u64 {
        (self.queue.len() / OUT_CHANNELS) as u64
    }

    pub fn queue_ms(&self) -> f32 {
        frames_to_us(self.queued_frames()) as f32 / 1000.0
    }

    pub fn sink_ms(&self) -> f32 {
        frames_to_us(self.sink_fill()) as f32 / 1000.0
    }

    pub fn has_room(&self) -> bool {
        self.queued_frames() < QUEUE_CAP_MS * OUT_RATE as u64 / 1000
    }

    pub fn push_packet(&mut self, data: &[u8], pts_us: i64) {
        let pcm = self.decoder.decode(data);
        let mut first = true;
        let mut at = pts_us;
        for p in pcm {
            self.push_pcm(p, if first { Some(pts_us) } else { None }, &mut at);
            first = false;
        }
        self.ended = false;
    }

    fn push_pcm(&mut self, pcm: Pcm, pts: Option<i64>, at: &mut i64) {
        self.stats.decoded_frames += pcm.frames() as u64;
        self.resampler.set_input_rate(pcm.rate);
        self.resampler.set_adjust(drift_adjust(self.queued_frames() + self.sink_fill()));
        self.stats.adjust = drift_adjust(self.queued_frames() + self.sink_fill());
        let out = self.resampler.process(&pcm.samples);
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        self.stats.peak = self.stats.peak.max(peak);
        let here = pts.unwrap_or(*at);
        self.marks.push_back((self.pushed, here));
        self.pushed += (out.len() / OUT_CHANNELS) as u64;
        *at = here + (pcm.frames() as u64 * 1_000_000 / pcm.rate.max(1) as u64) as i64;
        self.queue.extend(out);
    }

    fn sink_fill(&self) -> u64 {
        self.sink.delay_frames()
    }

    pub fn pump(&mut self) {
        if self.paused {
            return;
        }
        let space = self.sink.space_frames();
        let have = self.queue.len() / OUT_CHANNELS;
        let n = space.min(have);
        if n > 0 {
            let chunk: Vec<f32> = self.queue.drain(..n * OUT_CHANNELS).collect();
            self.sink.write(&chunk);
            self.written += n as u64;
            self.stats.written_frames += n as u64;
            self.underrun_open = false;
        } else if have == 0
            && self.written > 0
            && !self.ended
            && self.sink.delay_frames() == 0
            && !self.underrun_open
        {
            self.underrun_open = true;
            self.stats.underruns += 1;
            log::warn!("audio underrun after {} frames written", self.written);
        }
    }

    pub fn finish(&mut self) {
        self.ended = true;
    }

    pub fn is_drained(&self) -> bool {
        self.ended && self.queue.is_empty() && self.sink.delay_frames() == 0
    }

    pub fn clock_us(&mut self) -> Option<i64> {
        if self.is_drained() {
            return Some(i64::MAX / 2);
        }
        if let Some(f) = self.frozen {
            return Some(f);
        }
        self.live_clock_us()
    }

    fn live_clock_us(&mut self) -> Option<i64> {
        if self.marks.is_empty() || self.written == 0 {
            return None;
        }
        let played = self.written.saturating_sub(self.sink.delay_frames());
        let idx = self.marks.iter().rposition(|(cum, _)| *cum <= played)?;
        let (cum, pts) = self.marks[idx];
        while self.marks.len() > 2 && self.marks[1].0 <= played {
            self.marks.pop_front();
        }
        Some(pts + frames_to_us(played - cum))
    }

    pub fn set_paused(&mut self, on: bool) {
        if on == self.paused {
            return;
        }
        if on {
            self.frozen = self.live_clock_us();
        } else {
            self.frozen = None;
        }
        self.paused = on;
    }

    pub fn reset(&mut self) {
        self.decoder.reset();
        self.resampler.reset();
        self.sink.flush();
        self.queue.clear();
        self.marks.clear();
        self.pushed = 0;
        self.written = 0;
        self.frozen = None;
        self.underrun_open = false;
        self.ended = false;
    }
}
