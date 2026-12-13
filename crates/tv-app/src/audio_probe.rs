use std::sync::Mutex;
use std::time::Instant;

use crate::audio_health::AudioHealth;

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
    *RUNQ.lock().unwrap_or_else(|e| e.into_inner()) = RunQ::default();
}

pub fn sample_runq() {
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

pub fn health(
    drift_us: Option<i64>,
    video_fps: Option<f32>,
    source_fps: Option<f32>,
    tap: Option<&crate::stream_tap::TapReading>,
) -> AudioHealth {
    let live = crate::audio_sink::live();
    let real = live.as_ref().is_some_and(|l| l.device != "null");
    let mut h = AudioHealth {
        underruns: live.as_ref().filter(|_| real).map(|l| l.underruns),
        buffer_ms: live.as_ref().and_then(|l| l.queued_ms),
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
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    fn pin_this_thread_to(cpu: usize) {
        let tid = std::fs::read_link("/proc/thread-self")
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap();
        let status = std::process::Command::new("taskset")
            .args(["-cp", &cpu.to_string(), &tid])
            .output()
            .unwrap();
        assert!(status.status.success(), "{status:?}");
    }

    fn first_allowed_cpu() -> usize {
        let status = std::fs::read_to_string("/proc/thread-self/status").unwrap();
        let list = status
            .lines()
            .find_map(|l| l.strip_prefix("Cpus_allowed_list:"))
            .unwrap();
        list.trim().split(['-', ',']).next().unwrap().parse().unwrap()
    }

    #[test]
    fn a_starved_audio_thread_shows_more_cpu_wait_than_an_unloaded_one() {
        let cpu = first_allowed_cpu();
        fn wait_ms_of_a_sleeper(cpu: usize) -> f64 {
            let t = std::thread::spawn(move || {
                pin_this_thread_to(cpu);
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
        let quiet = (0..3)
            .map(|_| wait_ms_of_a_sleeper(cpu))
            .fold(f64::MAX, f64::min);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let hogs: Vec<_> = (0..3)
            .map(|_| {
                let s = stop.clone();
                std::thread::spawn(move || {
                    pin_this_thread_to(cpu);
                    while !s.load(Ordering::Relaxed) {
                        std::hint::spin_loop();
                    }
                })
            })
            .collect();
        let starved = wait_ms_of_a_sleeper(cpu);
        stop.store(true, Ordering::Relaxed);
        for h in hogs {
            h.join().unwrap();
        }
        assert!(starved > quiet, "quiet {quiet} starved {starved}");
    }

    #[test]
    fn the_null_output_reports_no_underruns_but_a_real_buffer_level() {
        let mut out = crate::audio_out::Output::null();
        out.write(&crate::audio_out::tone(0.05, 440.0, 0.1)).unwrap();
        crate::audio_sink::publish(&out);
        let h = health(Some(12_000), None, None, None);
        assert_eq!(h.underruns, None);
        assert!(h.buffer_ms.is_some());
        assert_eq!(h.drift_ms, Some(12));
        crate::audio_sink::clear_live();
    }
}
