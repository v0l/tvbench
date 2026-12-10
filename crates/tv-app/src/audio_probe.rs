use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gstreamer as gst;
use gstreamer::prelude::*;

use crate::audio_health::AudioHealth;

static BUFFERS: AtomicU64 = AtomicU64::new(0);
static DISCONT: AtomicU64 = AtomicU64::new(0);
static LATE: AtomicU64 = AtomicU64::new(0);
static LAST_PTS_NS: AtomicU64 = AtomicU64::new(u64::MAX);
static LAST_DURATION_NS: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct RunQ {
    last: Option<crate::thread_clock::Mark>,
    ms_per_s: Option<u32>,
}

static RUNQ: Mutex<RunQ> = Mutex::new(RunQ {
    last: None,
    ms_per_s: None,
});

pub fn reset() {
    for a in [&BUFFERS, &DISCONT, &LATE, &LAST_DURATION_NS] {
        a.store(0, Ordering::Relaxed);
    }
    LAST_PTS_NS.store(u64::MAX, Ordering::Relaxed);
    *RUNQ.lock().unwrap_or_else(|e| e.into_inner()) = RunQ::default();
}

pub fn attach(pad: &gst::Pad) {
    pad.add_probe(
        gst::PadProbeType::BUFFER | gst::PadProbeType::EVENT_UPSTREAM,
        |_, info| {
            match &info.data {
                Some(gst::PadProbeData::Buffer(b)) => on_buffer(b),
                Some(gst::PadProbeData::Event(e)) => on_event(e),
                _ => {}
            }
            gst::PadProbeReturn::Ok
        },
    );
}

fn on_buffer(b: &gst::BufferRef) {
    BUFFERS.fetch_add(1, Ordering::Relaxed);
    if b.flags().contains(gst::BufferFlags::DISCONT) {
        DISCONT.fetch_add(1, Ordering::Relaxed);
    }
    if let Some(pts) = b.pts() {
        LAST_PTS_NS.store(pts.nseconds(), Ordering::Relaxed);
    }
    if let Some(d) = b.duration() {
        LAST_DURATION_NS.store(d.nseconds(), Ordering::Relaxed);
    }
    sample_runq();
}

fn on_event(e: &gst::EventRef) {
    if let gst::EventView::Qos(q) = e.view() {
        let (_, _, diff, _) = q.get();
        if diff > gst::ClockTimeDiff::from(0) {
            LATE.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn sample_runq() {
    let mut r = RUNQ.lock().unwrap_or_else(|e| e.into_inner());
    let now = crate::thread_clock::mark();
    match r.last {
        Some(prev) if now.wall.duration_since(prev.wall).as_millis() >= 1000 => {
            let span = crate::thread_clock::Span::between(&prev, &now);
            r.ms_per_s = Some((span.runq_ms * 1000.0 / span.wall_ms) as u32);
            r.last = Some(now);
        }
        None => r.last = Some(now),
        _ => {}
    }
}

pub struct Counts {
    pub buffers: u64,
    pub late: u64,
    pub discont: u64,
}

pub fn queued_ms(position_ns: u64) -> Option<u32> {
    let last = LAST_PTS_NS.load(Ordering::Relaxed);
    if last == u64::MAX {
        return None;
    }
    let end = last + LAST_DURATION_NS.load(Ordering::Relaxed);
    Some((end.saturating_sub(position_ns) / 1_000_000) as u32)
}

pub fn counts() -> Counts {
    Counts {
        buffers: BUFFERS.load(Ordering::Relaxed),
        late: LATE.load(Ordering::Relaxed),
        discont: DISCONT.load(Ordering::Relaxed),
    }
}

pub fn health(
    drift_us: Option<i64>,
    video_fps: Option<f32>,
    source_fps: Option<f32>,
    tap: Option<&crate::stream_tap::TapReading>,
) -> AudioHealth {
    let c = counts();
    let real_sink = crate::audio_sink::live_factory().is_some_and(|f| f != "fakesink");
    let mut h = AudioHealth {
        underruns: real_sink
            .then(|| crate::pw_xruns::cached("tvbench", Duration::from_secs(2)))
            .flatten(),
        late_buffers: c.late,
        discont_buffers: c.discont,
        buffer_ms: crate::audio_sink::live_buffer_ms(),
        drift_ms: drift_us.map(|d| (d / 1000) as i32),
        runq_ms_per_s: RUNQ.lock().unwrap_or_else(|e| e.into_inner()).ms_per_s,
        video_fps,
        source_fps,
        ..Default::default()
    };
    if let Some(t) = tap {
        h.stream_errors_per_min = Some(t.errors_per_min);
        h.max_audio_gap_ms = Some(t.audio_gap_ms);
        h.source_silence_ms = Some(t.silence_ms);
        h.source_burst_kb_s = t.peak_kb_s;
        h.source_mean_kb_s = t.mean_kb_s;
    }
    h
}

static TRACER: Mutex<Option<Tracer>> = Mutex::new(None);

pub fn trace(h: &AudioHealth) {
    TRACER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(Tracer::new)
        .tick(h);
}

pub struct Tracer {
    last: Instant,
    enabled: bool,
}

impl Tracer {
    pub fn new() -> Tracer {
        Tracer {
            last: Instant::now(),
            enabled: std::env::var("TVBENCH_TRACE_LOOP").is_ok(),
        }
    }

    pub fn tick(&mut self, h: &AudioHealth) {
        if self.enabled && self.last.elapsed().as_secs() >= 5 {
            self.last = Instant::now();
            log::info!("{}", h.trace_line());
        }
    }
}

impl Default for Tracer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str, buffers: i32) -> Counts {
        gst::init().unwrap();
        reset();
        let pipeline = gst::parse::launch(&format!(
            "audiotestsrc num-buffers={buffers} ! {source} fakesink name=s sync=false"
        ))
        .unwrap();
        let sink = pipeline
            .downcast_ref::<gst::Bin>()
            .unwrap()
            .by_name("s")
            .unwrap();
        attach(&sink.static_pad("sink").unwrap());
        pipeline.set_state(gst::State::Playing).unwrap();
        let bus = pipeline.bus().unwrap();
        bus.timed_pop_filtered(
            gst::ClockTime::from_seconds(10),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        );
        pipeline.set_state(gst::State::Null).unwrap();
        counts()
    }

    #[test]
    fn a_plain_stream_counts_buffers_and_no_late_or_discont() {
        let c = run("", 20);
        assert_eq!(c.buffers, 20);
        assert_eq!(c.late, 0);
    }

    #[test]
    fn a_starved_audio_thread_shows_cpu_wait_that_an_idle_one_does_not() {
        fn wait_ms_of_a_sleeper() -> f64 {
            let t = std::thread::spawn(|| {
                let a = crate::thread_clock::mark();
                let end = Instant::now() + Duration::from_millis(400);
                while Instant::now() < end {
                    let spin = Instant::now();
                    while spin.elapsed() < Duration::from_millis(2) {}
                    std::thread::sleep(Duration::from_millis(1));
                }
                crate::thread_clock::Span::between(&a, &crate::thread_clock::mark()).runq_ms
            });
            t.join().unwrap()
        }
        let quiet = wait_ms_of_a_sleeper();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let n = std::thread::available_parallelism().map_or(4, |n| n.get()) * 3;
        let hogs: Vec<_> = (0..n)
            .map(|_| {
                let s = stop.clone();
                std::thread::spawn(move || {
                    while !s.load(Ordering::Relaxed) {
                        std::hint::spin_loop();
                    }
                })
            })
            .collect();
        let starved = wait_ms_of_a_sleeper();
        stop.store(true, Ordering::Relaxed);
        for h in hogs {
            h.join().unwrap();
        }
        assert!(starved > quiet + 20.0, "quiet {quiet} starved {starved}");
    }

    #[test]
    fn a_tampered_stream_shows_discont_buffers() {
        gst::init().unwrap();
        reset();
        let mut b = gst::Buffer::new();
        b.get_mut().unwrap().set_flags(gst::BufferFlags::DISCONT);
        on_buffer(&b);
        assert_eq!(counts().discont, 1);
    }
}
