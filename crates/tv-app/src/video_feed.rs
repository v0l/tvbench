use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use hwmedia::{Chunk, Event, FlushId, PresentEvent, PresentedVideoDecoder, SubmitError};
use lumina_video_core::presented_pacing::{
    DecodePacer, Gate, MAX_ADJUST, VIDEO_LEAD_US, video_gate,
};

use crate::play_metrics::FeedMeter;

pub type SharedClock = Arc<dyn Fn() -> f64 + Send + Sync>;

pub struct FeedState {
    decoder: Box<PresentedVideoDecoder>,
    waiting: VecDeque<Chunk>,
    pacer: DecodePacer,
    anchor: Option<(i64, f64)>,
    skipping: bool,
    awaiting_key: bool,
    paused: bool,
    closed: bool,
    events: VecDeque<Event<PresentEvent>>,
    meter: FeedMeter,
    dropped: u64,
    error: Option<String>,
}

impl FeedState {
    pub fn new(decoder: Box<PresentedVideoDecoder>, frame_us: Option<i64>) -> FeedState {
        let mut meter = FeedMeter::default();
        meter.set_frame_interval_us(frame_us);
        FeedState {
            decoder,
            waiting: VecDeque::new(),
            pacer: DecodePacer::default(),
            anchor: None,
            skipping: false,
            awaiting_key: true,
            paused: false,
            closed: false,
            events: VecDeque::new(),
            meter,
            dropped: 0,
            error: None,
        }
    }

    pub fn push(&mut self, chunk: Chunk) {
        self.pacer.push(chunk.pts_us);
        self.waiting.push_back(chunk);
    }

    pub fn estimate(&self, now: f64) -> Option<i64> {
        let (c, at) = self.anchor?;
        if c >= i64::MAX / 4 {
            return Some(c);
        }
        Some(c + ((now - at) * 1e6) as i64)
    }

    pub fn set_clock(&mut self, now: f64, sample: Option<i64>) {
        let Some(sample) = sample else {
            self.anchor = None;
            return;
        };
        let snap_us = self.meter.frame_interval_us().unwrap_or(VIDEO_LEAD_US);
        let next = match (self.anchor, self.estimate(now)) {
            (Some((_, at)), Some(est)) if (sample - est).abs() <= snap_us && !self.paused => {
                let slew = (MAX_ADJUST * (now - at) * 1e6) as i64;
                est + (sample - est).clamp(-slew, slew)
            }
            _ => sample,
        };
        self.anchor = Some((next, now));
    }

    fn poll_decoder(&mut self) {
        while let Some(e) = self.decoder.poll() {
            if let Event::Error(err) = &e {
                self.error = Some(err.to_string());
            }
            self.events.push_back(e);
        }
    }

    pub fn step(&mut self, now: f64) -> Option<f64> {
        self.poll_decoder();
        if self.paused || self.error.is_some() {
            return None;
        }
        loop {
            let front = self.waiting.front()?;
            let clock = self.estimate(now);
            let due = self.pacer.deadline().unwrap_or(front.pts_us);
            match video_gate(due, front.key, clock, self.skipping) {
                Gate::Wait => {
                    let c = clock?;
                    return Some((due - VIDEO_LEAD_US - c).max(0) as f64 / 1e6);
                }
                Gate::Drop => {
                    self.meter.dropped();
                    self.dropped += 1;
                    self.skipping = true;
                    self.waiting.pop_front();
                    self.pacer.release();
                }
                Gate::Submit => {
                    let chunk = self.waiting.pop_front()?;
                    if self.awaiting_key && !chunk.key {
                        self.pacer.release();
                        continue;
                    }
                    match self.decoder.submit(chunk) {
                        Ok(()) => {
                            self.awaiting_key = false;
                            self.meter.sent(now, due, clock);
                            self.skipping = false;
                            self.pacer.release();
                            self.poll_decoder();
                        }
                        Err(SubmitError::Full(chunk)) => {
                            self.waiting.push_front(chunk);
                            self.poll_decoder();
                            return None;
                        }
                        Err(SubmitError::Failed(e, _)) => {
                            self.error = Some(e.to_string());
                            return None;
                        }
                    }
                }
            }
        }
    }
}

type Shared = Arc<(Mutex<FeedState>, Condvar)>;

pub struct VideoFeed {
    shared: Shared,
    clock: SharedClock,
    thread: Option<JoinHandle<()>>,
}

fn run(shared: Shared, clock: SharedClock) {
    let (lock, cv) = &*shared;
    let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if st.closed {
            return;
        }
        let next = st.step(clock());
        st = match next {
            Some(secs) => {
                cv.wait_timeout(st, Duration::from_secs_f64(secs))
                    .unwrap_or_else(|e| e.into_inner())
                    .0
            }
            None => cv.wait(st).unwrap_or_else(|e| e.into_inner()),
        };
    }
}

impl VideoFeed {
    pub fn spawn(
        decoder: Box<PresentedVideoDecoder>,
        frame_us: Option<i64>,
        clock: SharedClock,
    ) -> VideoFeed {
        let shared: Shared = Arc::new((
            Mutex::new(FeedState::new(decoder, frame_us)),
            Condvar::new(),
        ));
        let s = shared.clone();
        let c = clock.clone();
        let thread = std::thread::Builder::new()
            .name("video-feed".into())
            .spawn(move || run(s, c))
            .ok();
        VideoFeed {
            shared,
            clock,
            thread,
        }
    }

    fn state(&self) -> MutexGuard<'_, FeedState> {
        self.shared.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wake(&self) {
        self.shared.1.notify_all();
    }

    pub fn push(&self, chunk: Chunk) {
        let now = (self.clock)();
        let mut st = self.state();
        st.push(chunk);
        st.step(now);
        drop(st);
        self.wake();
    }

    pub fn waiting(&self) -> usize {
        self.state().waiting.len()
    }

    pub fn set_clock(&self, sample: Option<i64>) {
        let now = (self.clock)();
        let mut st = self.state();
        st.set_clock(now, sample);
        st.step(now);
        drop(st);
        self.wake();
    }

    pub fn set_paused(&self, on: bool) {
        self.state().paused = on;
        self.wake();
    }

    pub fn take_events(&self) -> Vec<Event<PresentEvent>> {
        let mut st = self.state();
        if let Some(e) = st.error.take()
            && st.events.is_empty()
        {
            return vec![Event::Error(hwmedia::Error::invalid_state(e))];
        }
        st.events.drain(..).collect()
    }

    pub fn flush(&self) -> Result<FlushId, String> {
        let id = self.state().decoder.flush().map_err(|e| e.to_string());
        self.wake();
        id
    }

    pub fn reset(&self) -> Result<(), String> {
        let mut st = self.state();
        st.waiting.clear();
        st.pacer.clear();
        st.skipping = false;
        st.awaiting_key = true;
        st.anchor = None;
        st.events.clear();
        st.error = None;
        st.meter.restart();
        st.decoder.reset().map_err(|e| e.to_string())
    }

    pub fn with_decoder<R>(&self, f: impl FnOnce(&mut PresentedVideoDecoder) -> R) -> R {
        let mut st = self.state();
        f(st.decoder.as_mut())
    }

    pub fn dropped(&self) -> u64 {
        self.state().dropped
    }

    pub fn fill(&self, r: &mut crate::player::PipelineReading) {
        let st = self.state();
        st.meter.fill_sends(r);
        r.feed.get_or_insert_with(Default::default).held_video = st.waiting.len();
    }

    pub fn close(&mut self) {
        {
            let mut st = self.state();
            st.closed = true;
            st.decoder.close();
        }
        self.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for VideoFeed {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwmedia::{Codec, PresentTarget, PresentedVideoDecoderConfig, VideoDecoderConfig};

    const FRAME_US: i64 = 41_708;

    fn decoder() -> Box<PresentedVideoDecoder> {
        use hwmedia::fake::{FakeBackend, Script};
        use hwmedia::{
            Capabilities, CodecCaps, Direction, Implementation, Media, OutputModes, PresentCaps,
            PresentTargetKind,
        };
        let mut caps = Capabilities::empty("fake tv");
        let mut v = CodecCaps::new(
            Media::Video,
            Direction::Decode,
            Codec::Hevc,
            Implementation::Hardware,
        );
        v.max_width = 3840;
        v.max_height = 2160;
        v.max_instances = 2;
        v.output = OutputModes::present_only(PresentCaps {
            targets: vec![PresentTargetKind::Layer],
            clocks: vec![hwmedia::ClockOwner::Platform],
        });
        caps.entries.push(v);
        FakeBackend::shared(Script::new(caps))
            .open_presented_video_decoder(PresentedVideoDecoderConfig {
                decoder: VideoDecoderConfig {
                    codec: Codec::Hevc,
                    width: 3840,
                    height: 1604,
                    ..Default::default()
                },
                target: PresentTarget::Layer {
                    window: Some("w".into()),
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 802,
                },
                clock: hwmedia::ClockOwner::Platform,
            })
            .unwrap()
    }

    fn b_frame_order(gops: i64) -> Vec<(i64, bool)> {
        let mut out = Vec::new();
        for g in 0..gops {
            let base = g * 8 * FRAME_US;
            for (k, slot) in [0i64, 4, 2, 1, 3, 7, 6, 5].iter().enumerate() {
                out.push((base + slot * FRAME_US, k == 0));
            }
        }
        out
    }

    #[test]
    fn b_frames_in_decode_order_go_out_one_frame_apart_against_a_steady_clock() {
        let mut st = FeedState::new(decoder(), None);
        for (pts, key) in b_frame_order(6) {
            st.push(Chunk::new(vec![0; 64], pts, key));
        }
        let mut now = 0.0f64;
        let mut clock_us = 0i64;
        while now < 1.8 {
            if (now * 1000.0) as i64 % 33 == 0 {
                st.set_clock(now, Some(clock_us));
            }
            st.step(now);
            now += 0.001;
            clock_us += 1000;
        }
        let mut r = crate::player::PipelineReading::default();
        st.meter.fill_sends(&mut r);
        let f = r.feed.clone().unwrap();
        let gap = f.send_gap_ms.unwrap();
        assert_eq!(r.dropped_frames, Some(0), "{r:?}");
        assert!(f.sent >= 40, "{f:?}");
        assert!(
            (gap.median_ms - 41.7).abs() < 1.5 && gap.p99_ms < 45.0,
            "{gap:?}"
        );
        assert_eq!(f.frame_interval_ms.map(|v| v.round()), Some(42.0));
    }

    #[test]
    fn a_live_join_in_the_middle_of_a_gop_waits_for_the_first_key_chunk() {
        let mut st = FeedState::new(decoder(), Some(FRAME_US));
        for (i, pts) in (0..12i64).map(|i| i * FRAME_US).enumerate() {
            st.push(Chunk::new(vec![0; 64], pts, i == 5));
        }
        st.set_clock(0.0, Some(0));
        let mut now = 0.0f64;
        let mut clock_us = 0i64;
        while now < 0.6 {
            st.set_clock(now, Some(clock_us));
            st.step(now);
            now += 0.001;
            clock_us += 1000;
        }
        assert!(st.error.is_none(), "{:?}", st.error);
        let mut r = crate::player::PipelineReading::default();
        st.meter.fill_sends(&mut r);
        assert_eq!(r.feed.unwrap().sent, 7);
    }

    #[test]
    fn the_clock_is_held_smooth_between_coarse_audio_samples() {
        let mut st = FeedState::new(decoder(), Some(FRAME_US));
        st.set_clock(0.0, Some(0));
        st.set_clock(0.033, Some(20_000));
        let est = st.estimate(0.033).unwrap();
        assert!((est - 33_000).abs() < 1_000, "{est}");
        st.set_clock(0.040, Some(500_000));
        assert_eq!(st.estimate(0.040), Some(500_000));
    }
}
