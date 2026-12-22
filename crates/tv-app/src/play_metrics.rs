use lumina_video_core::player_api::PipelineReading;
use lumina_video_core::present_meter::WaitStats;

use lumina_video_core::metrics::feed::{STALL_MS, Series};
use lumina_video_core::present_meter::ShownReading;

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
        self.interval_ms
            .stats()
            .map(|s| s.median_ms)
            .filter(|v| *v > 0.0)
            .map(|v| 1000.0 / v)
    }
}

fn dash<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
}

fn spread(v: Option<WaitStats>) -> String {
    v.map(|s| format!("{:.1}/{:.1}", s.median_ms, s.p99_ms))
        .unwrap_or_else(|| "-".into())
}

fn mbit_kb(v: Option<u32>) -> String {
    v.map(|kb| format!("{:.1}", kb as f64 * 8.0 / 1000.0))
        .unwrap_or_else(|| "-".into())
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
        ui.fps()
            .map(|v| format!("{v:.0}"))
            .unwrap_or_else(|| "-".into()),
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

fn secs_or_dash(us: Option<i64>) -> String {
    us.map_or_else(|| "-".into(), |v| format!("{:.3}", v as f64 / 1e6))
}

fn gap_ms(from_us: Option<i64>, to_us: Option<i64>) -> String {
    match (from_us, to_us) {
        (Some(a), Some(b)) => format!("{:+.0}", (a - b) as f64 / 1000.0),
        _ => "-".into(),
    }
}

pub fn sync_line(r: &PipelineReading) -> String {
    let f = r.feed.clone().unwrap_or_default();
    let audio_us = Some((f.position_secs * 1e6) as i64);
    format!(
        "sync audio {} sent {} shown {} | sent-audio {} ms | shown-audio {} ms",
        secs_or_dash(audio_us),
        secs_or_dash(f.last_sent_pts_us),
        secs_or_dash(f.displayed_pts_us),
        gap_ms(f.last_sent_pts_us, audio_us),
        gap_ms(f.displayed_pts_us, audio_us),
    )
}

pub fn log_line(ui: &UiMeter, r: &PipelineReading) -> String {
    let mut line = log_line_base(ui, r);
    line.push_str(" | ");
    line.push_str(&sync_line(r));
    line
}

fn log_line_base(ui: &UiMeter, r: &PipelineReading) -> String {
    let f = r.feed.clone().unwrap_or_default();
    let health = r.audio_health.clone().unwrap_or_default();
    format!(
        "metrics pos {:.1} {}ui_fps {} ui_frame {} ui_int {} stalls {} sent {} dropped {} late {} jumps {} send_gap {} feed_gap {} lead {} ndl_q {} ndl_min {} ndl_empty {} held {} audio_ms {} sink_ms {} underruns {} adjust {} ra_kb {} ra_pct {} dry {} net_1s {} net_10s {}",
        f.position_secs,
        shown_log(r),
        ui.fps()
            .map(|v| format!("{v:.0}"))
            .unwrap_or_else(|| "-".into()),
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
        f.sink_delay_ms
            .map(|v| format!("{v:.0}"))
            .unwrap_or_else(|| "-".into()),
        dash(health.underruns),
        f.resample_adjust
            .map(|v| format!("{v:.4}"))
            .unwrap_or_else(|| "-".into()),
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
    use lumina_video_core::metrics::feed::FeedReading;

    #[test]
    fn the_sync_line_prints_the_audio_and_sent_positions_and_their_gap() {
        let r = PipelineReading {
            feed: Some(FeedReading {
                position_secs: 100.0,
                last_sent_pts_us: Some(100_300_000),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            sync_line(&r),
            "sync audio 100.000 sent 100.300 shown - | sent-audio +300 ms | shown-audio - ms"
        );
        assert!(sync_line(&PipelineReading::default()).contains("sent - shown - |"));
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
    fn a_desktop_reading_draws_no_feed_rows_and_a_feed_reading_keeps_them() {
        let mut u = UiMeter::default();
        u.frame(5.0, 8.3);
        let mut r = PipelineReading {
            decoder: Some(lumina_video_core::player_api::DecoderPick::named(
                "hwmedia:nvidia",
                true,
            )),
            shown: Some(ShownReading {
                shown_fps: 25.0,
                shown: 9,
                ..Default::default()
            }),
            ..PipelineReading::default()
        };
        let text = stats_lines(&u, Some(&r)).join("\n");
        for word in ["shown 25.0 fps", "shown interval", "unseen"] {
            assert!(text.contains(word), "{word} missing from {text}");
        }
        for word in [
            "send gap",
            "ndl queue",
            "jumps",
            "read ahead",
            "net ",
            " - ",
        ] {
            assert!(!text.contains(word), "{word} drawn on desktop: {text}");
        }
        r.feed = Some(FeedReading {
            sent: 4,
            read_ahead_kb: Some(10),
            ..Default::default()
        });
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
            feed: Some(FeedReading {
                sent: 1,
                read_ahead_kb: Some(1),
                sink_delay_ms: Some(5.0),
                ..Default::default()
            }),
            audio_health: Some(lumina_video_core::metrics::audio_health::AudioHealth {
                buffer_ms: Some(10),
                underruns: Some(0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let text = stats_lines(&u, Some(&r)).join("\n");
        for word in [
            "fps",
            "frame",
            "sent",
            "dropped",
            "late",
            "lead",
            "ndl queue",
            "audio buffer",
            "underruns",
            "read ahead",
            "net",
        ] {
            assert!(text.contains(word), "{word} missing from {text}");
        }
        assert!(log_line(&u, &r).starts_with("metrics pos "));
    }
}
