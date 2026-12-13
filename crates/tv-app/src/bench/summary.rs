use serde::{Deserialize, Serialize};

use super::model::{FrameRec, Marker, Meta};
use super::sysinfo::Sample;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bound {
    Thermal,
    Decode,
    Render,
    Present,
    WithinBudget,
    Unclear,
}

impl Bound {
    pub fn label(self) -> &'static str {
        match self {
            Bound::Thermal => "thermal bound",
            Bound::Decode => "decode bound",
            Bound::Render => "render bound",
            Bound::Present => "present bound",
            Bound::WithinBudget => "within budget",
            Bound::Unclear => "no single cause",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub name: String,
    pub frames: u64,
    pub duration_secs: f64,
    pub fps: f64,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub max_ms: f32,
    pub over_budget_pct: f32,
    pub mean_build_ms: f32,
    pub mean_encode_ms: f32,
    pub mean_present_ms: f32,
    #[serde(default)]
    pub pass_ms: Vec<(String, f32)>,
    pub decoder: Option<String>,
    pub hardware: Option<bool>,
    pub source: Option<String>,
    pub src_fps: Option<f32>,
    pub decoded_fps: Option<f32>,
    pub dropped_pct: Option<f32>,
    #[serde(default)]
    pub decoded_frames: Option<u64>,
    #[serde(default)]
    pub dropped_frames: Option<u64>,
    pub mean_pull_ms: Option<f32>,
    pub cpu_mean: Vec<f32>,
    pub cpu_max: Vec<f32>,
    pub decoder_thread_max_pct: Option<f32>,
    pub max_temp_c: Option<f32>,
    pub throttled: bool,
    pub bound: Option<Bound>,
    pub sentence: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub overall: Stats,
    pub steps: Vec<Stats>,
    pub basis: Vec<String>,
}

pub fn percentile(sorted: &[f32], p: f64) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (p * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

pub const SATURATED_THREAD_PCT: f32 = 99.0;

pub fn basis_lines() -> Vec<String> {
    vec![
        "Budget is the display refresh interval read from the DRM mode or the monitor, nothing else.".into(),
        "p50, p95, p99 are nearest rank percentiles of total frame time. Over budget is the share of frames above the refresh interval.".into(),
        "Thermal bound: the firmware throttle flags or the undervoltage alarm were set now in at least one sample.".into(),
        "Decode bound: the busiest thread of the process used a whole core (99 percent or more, one scheduler tick of a one second sample) or, without per thread data, the mean of all cores did, and the decoded rate was below the source rate.".into(),
        "Render bound: mean scene build plus encode time was above the refresh interval.".into(),
        "Present bound: frames went over budget and the mean wait for present was larger than build plus encode.".into(),
        "Per frame dropped percent is the frame scheduler's dropped count over decoded plus dropped.".into(),
    ]
}

fn mean(it: impl Iterator<Item = f32>) -> f32 {
    let (s, n) = it.fold((0.0f64, 0u64), |(s, n), x| (s + x as f64, n + 1));
    if n == 0 { 0.0 } else { (s / n as f64) as f32 }
}

fn stats_for(name: &str, frames: &[&FrameRec], samples: &[&Sample], interval_ms: f32) -> Stats {
    let mut st = Stats {
        name: name.to_string(),
        frames: frames.len() as u64,
        ..Stats::default()
    };
    if frames.is_empty() {
        st.sentence = "no frames were recorded".into();
        return st;
    }
    let t0 = frames.first().map(|f| f.t).unwrap_or(0.0);
    let t1 = frames.last().map(|f| f.t).unwrap_or(0.0);
    st.duration_secs = t1 - t0;
    st.fps = if st.duration_secs > 0.0 {
        (frames.len() as f64 - 1.0) / st.duration_secs
    } else {
        0.0
    };
    let mut totals: Vec<f32> = frames.iter().map(|f| f.total_ms).collect();
    totals.sort_by(|a, b| a.total_cmp(b));
    st.p50_ms = percentile(&totals, 0.50);
    st.p95_ms = percentile(&totals, 0.95);
    st.p99_ms = percentile(&totals, 0.99);
    st.max_ms = totals.last().copied().unwrap_or(0.0);
    let over = frames.iter().filter(|f| f.total_ms > interval_ms).count();
    st.over_budget_pct = over as f32 * 100.0 / frames.len() as f32;
    st.mean_build_ms = mean(frames.iter().map(|f| f.build_ms));
    st.mean_encode_ms = mean(frames.iter().map(|f| f.encode_ms));
    st.mean_present_ms = mean(frames.iter().map(|f| f.present_ms));
    st.pass_ms = mean_passes(frames);

    let players: Vec<_> = frames.iter().filter_map(|f| f.player.as_ref()).collect();
    let player_times: Vec<f64> = frames
        .iter()
        .filter(|f| f.player.is_some())
        .map(|f| f.t)
        .collect();
    if let (Some(first), Some(last)) = (players.first(), players.last()) {
        st.decoder = Some(last.decoder.clone());
        st.hardware = Some(last.hardware);
        st.source = Some(format!("{}x{}", last.src_w, last.src_h));
        st.src_fps = last.src_fps;
        let secs = player_times.last().copied().unwrap_or(0.0)
            - player_times.first().copied().unwrap_or(0.0);
        let decoded = last.decoded.saturating_sub(first.decoded);
        if secs > 0.0 {
            st.decoded_fps = Some((decoded as f64 / secs) as f32);
        }
        let dropped = last.dropped.saturating_sub(first.dropped);
        let seen = decoded + dropped;
        st.decoded_frames = Some(decoded);
        st.dropped_frames = Some(dropped);
        if seen > 0 {
            st.dropped_pct = Some(dropped as f32 * 100.0 / seen as f32);
        }
        st.mean_pull_ms = Some(mean(players.iter().map(|p| p.pull_ms)));
    }

    let cores = samples.iter().map(|s| s.cpu_pct.len()).max().unwrap_or(0);
    for c in 0..cores {
        let vals: Vec<f32> = samples
            .iter()
            .filter_map(|s| s.cpu_pct.get(c).copied())
            .collect();
        st.cpu_mean.push(mean(vals.iter().copied()));
        st.cpu_max.push(vals.iter().copied().fold(0.0, f32::max));
    }
    st.decoder_thread_max_pct = samples
        .iter()
        .filter_map(|s| s.top_threads.first().map(|t| t.1))
        .fold(None, |a: Option<f32>, v| Some(a.map_or(v, |a| a.max(v))));
    st.max_temp_c = samples
        .iter()
        .filter_map(|s| s.temp_c)
        .fold(None, |a: Option<f32>, v| Some(a.map_or(v, |a| a.max(v))));
    st.throttled = samples.iter().any(|s| s.is_throttled());
    st.bound = Some(classify(&st, interval_ms));
    st.sentence = sentence(&st, interval_ms);
    st
}

pub fn classify(st: &Stats, interval_ms: f32) -> Bound {
    if st.throttled {
        return Bound::Thermal;
    }
    if let (Some(decoded), Some(src)) = (st.decoded_fps, st.src_fps) {
        let thread_saturated = match st.decoder_thread_max_pct {
            Some(p) => p >= SATURATED_THREAD_PCT,
            None => {
                !st.cpu_mean.is_empty()
                    && st.cpu_mean.iter().sum::<f32>() / st.cpu_mean.len() as f32
                        >= SATURATED_THREAD_PCT
            }
        };
        if thread_saturated && decoded < src {
            return Bound::Decode;
        }
    }
    if st.mean_build_ms + st.mean_encode_ms > interval_ms {
        return Bound::Render;
    }
    if st.over_budget_pct > 0.0 && st.mean_present_ms > st.mean_build_ms + st.mean_encode_ms {
        return Bound::Present;
    }
    if st.over_budget_pct == 0.0 {
        Bound::WithinBudget
    } else {
        Bound::Unclear
    }
}

fn sentence(st: &Stats, interval_ms: f32) -> String {
    let bound = st.bound.unwrap_or(Bound::Unclear);
    match bound {
        Bound::Thermal => "Thermal bound: the firmware reported throttling or undervoltage during this part of the run.".into(),
        Bound::Decode => format!(
            "Decode bound: the busiest thread used {:.0} percent of a core and {} decoded {:.1} frames per second against a source of {:.1}, with {:.1} ms per frame spent pulling.",
            st.decoder_thread_max_pct.unwrap_or(0.0),
            st.decoder.clone().unwrap_or_else(|| "the decoder".into()),
            st.decoded_fps.unwrap_or(0.0),
            st.src_fps.unwrap_or(0.0),
            st.mean_pull_ms.unwrap_or(0.0)
        ),
        Bound::Render => format!(
            "Render bound: building the scene took {:.1} ms and encoding {:.1} ms, together over the {:.1} ms refresh interval.",
            st.mean_build_ms, st.mean_encode_ms, interval_ms
        ),
        Bound::Present => format!(
            "Present bound: {:.1} percent of frames were over {:.1} ms and the wait for present averaged {:.1} ms against {:.1} ms of CPU work.",
            st.over_budget_pct,
            interval_ms,
            st.mean_present_ms,
            st.mean_build_ms + st.mean_encode_ms
        ),
        Bound::WithinBudget => format!(
            "Every frame met the {interval_ms:.1} ms refresh interval."
        ),
        Bound::Unclear => format!(
            "{:.1} percent of frames were over {:.1} ms and no single cause stood out from the counters.",
            st.over_budget_pct, interval_ms
        ),
    }
}

pub fn summarise(
    meta: &Meta,
    frames: &[FrameRec],
    markers: &[Marker],
    samples: &[Sample],
) -> Summary {
    let all_frames: Vec<&FrameRec> = frames.iter().collect();
    let all_samples: Vec<&Sample> = samples.iter().collect();
    let overall = stats_for(&meta.scenario, &all_frames, &all_samples, meta.interval_ms);
    let mut steps = Vec::new();
    for (k, m) in markers.iter().enumerate() {
        let fs: Vec<&FrameRec> = frames.iter().filter(|f| f.step as usize == k).collect();
        if fs.is_empty() {
            continue;
        }
        let t0 = fs.first().map(|f| f.t).unwrap_or(0.0);
        let t1 = fs.last().map(|f| f.t).unwrap_or(0.0);
        let ss: Vec<&Sample> = samples
            .iter()
            .filter(|s| s.t >= t0 && s.t <= t1 + 1.0)
            .collect();
        steps.push(stats_for(&m.name, &fs, &ss, meta.interval_ms));
    }
    Summary {
        overall,
        steps,
        basis: basis_lines(),
    }
}

pub fn headline(s: &Stats) -> String {
    let decoder = match (&s.decoder, s.hardware) {
        (Some(d), Some(true)) => format!(", {d} hardware"),
        (Some(d), _) => format!(", {d} software"),
        _ => String::new(),
    };
    format!(
        "{:.1} fps, p95 {:.1} ms, {:.0} percent over budget{decoder}, {}",
        s.fps,
        s.p95_ms,
        s.over_budget_pct,
        s.bound.map(Bound::label).unwrap_or("unknown")
    )
}

pub fn mean_passes(frames: &[&FrameRec]) -> Vec<(String, f32)> {
    let mut sums: Vec<(String, f64, u64)> = Vec::new();
    for f in frames {
        for (n, ms) in &f.passes {
            match sums.iter_mut().find(|s| s.0 == *n) {
                Some(s) => {
                    s.1 += *ms as f64;
                    s.2 += 1;
                }
                None => sums.push((n.clone(), *ms as f64, 1)),
            }
        }
    }
    let timed = frames
        .iter()
        .filter(|f| !f.passes.is_empty())
        .count()
        .max(1);
    sums.into_iter()
        .map(|(n, s, _)| (n, (s / timed as f64) as f32))
        .collect()
}

pub fn pass_table(passes: &[(String, f32)], _name: &str) -> String {
    let (coverage, passes): (Vec<_>, Vec<_>) = passes
        .iter()
        .partition(|p| p.0.starts_with("mpx_") || p.0.starts_with("quads_"));
    let total: f32 = passes.iter().map(|p| p.1).sum();
    let mut out = format!(
        "\nGPU time per pass, mean per frame\n{:<20} {:>8} {:>7}\n",
        "pass", "ms", "share"
    );
    for (n, ms) in &passes {
        let share = if total > 0.0 { ms * 100.0 / total } else { 0.0 };
        out += &format!("{n:<20} {ms:>8.3} {share:>6.1}%\n");
    }
    out += &format!("{:<20} {total:>8.3}\n", "all passes");
    if !coverage.is_empty() {
        out += "\nPixels covered per frame by draw kind (megapixels, quad count)\n";
        let mut all = 0.0;
        for (n, v) in &coverage {
            if let Some(kind) = n.strip_prefix("mpx_") {
                let key = format!("quads_{kind}");
                let count = coverage.iter().find(|c| c.0 == key).map_or(0.0, |c| c.1);
                out += &format!("{kind:<20} {v:>8.2} {count:>7.0}\n");
                all += v;
            }
        }
        out += &format!("{:<20} {all:>8.2}\n", "all kinds");
    }
    out
}

pub fn text(summary: &Summary, meta: &Meta) -> String {
    let mut out = String::new();
    out += &format!(
        "scenario {}  {}x{} at {:.2} Hz ({}), budget {:.2} ms\nadapter {} ({}){}\n\n",
        meta.scenario,
        meta.width,
        meta.height,
        meta.refresh_hz,
        meta.refresh_source,
        meta.interval_ms,
        meta.adapter,
        meta.backend,
        if meta.software_renderer {
            ", SOFTWARE Vulkan"
        } else {
            ""
        }
    );
    for st in std::iter::once(&summary.overall).chain(summary.steps.iter()) {
        out += &format!(
            "{:<24} {:>6} frames  {:>6.1} fps  p50 {:>6.2}  p95 {:>6.2}  p99 {:>6.2}  max {:>7.2} ms  over {:>5.1}%\n",
            st.name,
            st.frames,
            st.fps,
            st.p50_ms,
            st.p95_ms,
            st.p99_ms,
            st.max_ms,
            st.over_budget_pct
        );
    }
    let o = &summary.overall;
    if !o.pass_ms.is_empty() {
        out += &pass_table(&o.pass_ms, &o.name);
    }
    if let Some(d) = &o.decoder {
        out += &format!(
            "\ndecoder {d} ({}), source {} at {:.2} fps, decoded {:.1} fps, dropped {:.1} percent\n",
            if o.hardware == Some(true) {
                "hardware"
            } else {
                "software"
            },
            o.source.clone().unwrap_or_default(),
            o.src_fps.unwrap_or(0.0),
            o.decoded_fps.unwrap_or(0.0),
            o.dropped_pct.unwrap_or(0.0)
        );
    }
    if !o.cpu_mean.is_empty() {
        let cores: Vec<String> = o
            .cpu_mean
            .iter()
            .zip(&o.cpu_max)
            .enumerate()
            .map(|(i, (m, x))| format!("cpu{i} {m:.0}/{x:.0}"))
            .collect();
        out += &format!("cpu mean/max percent  {}\n", cores.join("  "));
    }
    match o.max_temp_c {
        Some(t) => {
            out += &format!(
                "highest temperature {t:.1} C, throttling {}\n",
                if o.throttled { "seen" } else { "not seen" }
            )
        }
        None => out += "temperature not available on this machine\n",
    }
    out += &format!("\n{}\n", o.sentence);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::model::PlayerFrame;

    fn frame(i: u64, total: f32) -> FrameRec {
        FrameRec {
            i,
            t: i as f64 * 0.01,
            total_ms: total,
            build_ms: 1.0,
            encode_ms: 1.0,
            present_ms: 1.0,
            ..FrameRec::default()
        }
    }

    #[test]
    fn pass_times_are_averaged_per_frame_and_printed_as_a_table() {
        let frames: Vec<FrameRec> = (0..4)
            .map(|i| FrameRec {
                passes: vec![("scene".into(), 2.0 + i as f32), ("blur_h".into(), 1.0)],
                ..frame(i, 10.0)
            })
            .collect();
        let meta = Meta {
            scenario: "menus".into(),
            interval_ms: 16.67,
            ..Meta::default()
        };
        let s = summarise(&meta, &frames, &[], &[]);
        assert_eq!(s.overall.pass_ms[0], ("scene".to_string(), 3.5));
        assert_eq!(s.overall.pass_ms[1], ("blur_h".to_string(), 1.0));
        let t = text(&s, &meta);
        assert!(t.contains("GPU time per pass") && t.contains("scene") && t.contains("all passes"));
    }

    #[test]
    fn percentiles_use_nearest_rank_on_a_hand_made_list() {
        let v: Vec<f32> = (1..=100).map(|x| x as f32).collect();
        assert_eq!(percentile(&v, 0.50), 50.0);
        assert_eq!(percentile(&v, 0.95), 95.0);
        assert_eq!(percentile(&v, 0.99), 99.0);
        assert_eq!(percentile(&[7.0], 0.99), 7.0);
        assert_eq!(percentile(&[], 0.5), 0.0);
    }

    #[test]
    fn stats_count_frames_over_the_refresh_interval() {
        let meta = Meta {
            scenario: "t".into(),
            interval_ms: 8.0,
            ..Meta::default()
        };
        let mut frames: Vec<FrameRec> = (0..90).map(|i| frame(i, 5.0)).collect();
        frames.extend((90..100).map(|i| frame(i, 20.0)));
        let s = summarise(&meta, &frames, &[], &[]);
        let o = &s.overall;
        assert_eq!(o.frames, 100);
        assert_eq!(o.p50_ms, 5.0);
        assert_eq!(o.p95_ms, 20.0);
        assert_eq!(o.max_ms, 20.0);
        assert!((o.over_budget_pct - 10.0).abs() < 1e-3);
        assert!((o.fps - 99.0 / 0.99).abs() < 0.01);
    }

    fn player(decoded: u64, dropped: u64) -> PlayerFrame {
        PlayerFrame {
            decoder: "avdec_h264".into(),
            src_w: 3840,
            src_h: 2160,
            src_fps: Some(24.0),
            decoded,
            dropped,
            pull_ms: 30.0,
            ..PlayerFrame::default()
        }
    }

    fn run(
        build: f32,
        encode: f32,
        present: f32,
        total: f32,
        thread: Option<f32>,
        decoded_per_sec: u64,
        throttled: bool,
    ) -> Stats {
        let meta = Meta {
            scenario: "t".into(),
            interval_ms: 8.33,
            ..Meta::default()
        };
        let frames: Vec<FrameRec> = (0..101)
            .map(|i| FrameRec {
                build_ms: build,
                encode_ms: encode,
                present_ms: present,
                total_ms: total,
                t: i as f64 * 0.01,
                player: Some(player(i * decoded_per_sec / 100, i / 10)),
                ..frame(i, total)
            })
            .collect();
        let samples = vec![Sample {
            t: 0.5,
            cpu_pct: vec![40.0, 40.0],
            top_threads: thread.map(|p| ("dec".to_string(), p)).into_iter().collect(),
            throttled: throttled.then_some(0x1),
            ..Sample::default()
        }];
        summarise(&meta, &frames, &[], &samples).overall
    }

    #[test]
    fn decode_bound_needs_a_saturated_thread_and_a_slow_decoded_rate() {
        let s = run(1.0, 1.0, 1.0, 70.0, Some(100.0), 13, false);
        assert_eq!(s.bound, Some(Bound::Decode));
        assert!(s.sentence.contains("Decode bound"));
        assert!(s.dropped_pct.unwrap() > 0.0);
        let keeping_up = run(1.0, 1.0, 1.0, 70.0, Some(100.0), 24, false);
        assert_ne!(keeping_up.bound, Some(Bound::Decode));
        let idle_thread = run(1.0, 1.0, 1.0, 70.0, Some(40.0), 13, false);
        assert_ne!(idle_thread.bound, Some(Bound::Decode));
    }

    #[test]
    fn render_bound_when_build_plus_encode_exceeds_the_interval() {
        let s = run(6.0, 5.0, 1.0, 12.0, Some(10.0), 24, false);
        assert_eq!(s.bound, Some(Bound::Render));
    }

    #[test]
    fn present_bound_when_the_wait_dominates_over_budget_frames() {
        let s = run(1.0, 1.0, 20.0, 22.0, Some(10.0), 24, false);
        assert_eq!(s.bound, Some(Bound::Present));
    }

    #[test]
    fn thermal_wins_and_a_clean_run_is_within_budget() {
        let hot = run(6.0, 5.0, 1.0, 12.0, Some(100.0), 13, true);
        assert_eq!(hot.bound, Some(Bound::Thermal));
        let ok = run(1.0, 1.0, 1.0, 5.0, Some(10.0), 24, false);
        assert_eq!(ok.bound, Some(Bound::WithinBudget));
        assert!(headline(&ok).contains("within budget"));
    }

    #[test]
    fn steps_are_summarised_by_marker_and_text_prints_them() {
        let meta = Meta {
            scenario: "menus".into(),
            interval_ms: 8.0,
            refresh_hz: 120.0,
            ..Meta::default()
        };
        let markers = vec![
            Marker {
                name: "a".into(),
                t: 0.0,
                frame: 0,
            },
            Marker {
                name: "b".into(),
                t: 0.1,
                frame: 10,
            },
        ];
        let frames: Vec<FrameRec> = (0..20)
            .map(|i| FrameRec {
                step: (i / 10) as u32,
                ..frame(i, if i < 10 { 4.0 } else { 30.0 })
            })
            .collect();
        let s = summarise(&meta, &frames, &markers, &[]);
        assert_eq!(s.steps.len(), 2);
        assert_eq!(s.steps[0].over_budget_pct, 0.0);
        assert_eq!(s.steps[1].over_budget_pct, 100.0);
        let t = text(&s, &meta);
        assert!(
            t.contains("menus")
                && t.contains("120.00 Hz")
                && t.contains("temperature not available")
        );
    }
}
