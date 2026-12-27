use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;

use crate::layout::Layout;
use crate::play_metrics::{ProcessMeter, UiMeter, bits_per_sec, log_line, stats_lines};
use crate::theme::Hue;
use lumina_video_core::player_api::PipelineReading;

pub const LOG_EVERY_SECS: f64 = 1.0;
const MARGIN: f32 = 24.0;
const MAX_W: f32 = 980.0;
const PAD: f32 = 14.0;
const LINE_H: f32 = 28.0;
const TEXT_SIZE: f32 = 20.0;
const SPARK_H: f32 = 56.0;
const SPARK_BARS: usize = 120;
const STRIP_H: f32 = 30.0;
const STRIP_GAP: f32 = 6.0;
const STRIP_LABEL_W: f32 = 170.0;
const STRIP_TEXT_SIZE: f32 = 16.0;
const STRIP_SAMPLE_SECS: f64 = 0.1;
const EMPTY_FRACTION: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strip {
    ReadAhead,
    AudioBuffer,
    VideoHeld,
    Network,
}

pub const STRIPS: [Strip; 4] = [
    Strip::ReadAhead,
    Strip::AudioBuffer,
    Strip::VideoHeld,
    Strip::Network,
];

impl Strip {
    pub fn label(self) -> &'static str {
        match self {
            Strip::ReadAhead => "read ahead",
            Strip::AudioBuffer => "audio buffer",
            Strip::VideoHeld => "video held",
            Strip::Network => "network",
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Strip::ReadAhead => "%",
            Strip::AudioBuffer => " ms",
            Strip::VideoHeld => "",
            Strip::Network => " Mbit/s",
        }
    }

    fn fixed_top(self) -> Option<f32> {
        (self == Strip::ReadAhead).then_some(100.0)
    }

    pub fn sample(self, r: &PipelineReading) -> Option<f32> {
        match self {
            Strip::ReadAhead => r.buffer_percent.map(|v| v as f32),
            Strip::AudioBuffer => r.audio_health.as_ref()?.buffer_ms.map(|v| v as f32),
            Strip::VideoHeld => r
                .feed
                .as_ref()
                .filter(|f| f.sent > 0)
                .map(|f| f.held_video as f32),
            Strip::Network => r
                .feed
                .as_ref()?
                .net_last_second_kb_s
                .map(|kb| (bits_per_sec(kb) / 1e6) as f32),
        }
    }
}

pub fn strip_top(strip: Strip, values: &[f32]) -> f32 {
    strip
        .fixed_top()
        .unwrap_or_else(|| values.iter().cloned().fold(1.0f32, f32::max))
}

pub fn strip_fractions(strip: Strip, values: &[f32]) -> Vec<f32> {
    let top = strip_top(strip, values);
    values.iter().map(|v| (v / top).clamp(0.02, 1.0)).collect()
}

#[derive(Default)]
pub struct DebugOsd {
    pub shown: bool,
    pub ui: UiMeter,
    pub process: ProcessMeter,
    pub first_frame_ms: Option<u32>,
    last_log: Option<f64>,
    strips: [lumina_video_core::metrics::feed::Series; STRIPS.len()],
    next_strip_sample: Option<f64>,
}

fn strips_height(strips: usize) -> f32 {
    strips as f32 * (STRIP_H + STRIP_GAP)
}

pub fn panel_rect(lay: &Layout, lines: usize) -> Rect {
    panel_rect_with(lay, lines, 0)
}

pub fn panel_rect_with(lay: &Layout, lines: usize, strips: usize) -> Rect {
    let w = (lay.w - 2.0 * MARGIN).clamp(0.0, MAX_W);
    let h = 2.0 * PAD + lines as f32 * LINE_H + SPARK_H + strips_height(strips);
    Rect::new(lay.w - MARGIN - w, MARGIN, w, h.min(lay.h - 2.0 * MARGIN))
}

pub fn strip_rects(panel: Rect, lines: usize, index: usize) -> (Rect, Rect) {
    let y = panel.y + PAD + lines as f32 * LINE_H + SPARK_H + index as f32 * (STRIP_H + STRIP_GAP);
    let inner_w = panel.w - 2.0 * PAD;
    let label_w = STRIP_LABEL_W.min(inner_w * 0.45);
    (
        Rect::new(panel.x + PAD, y, label_w, STRIP_H),
        Rect::new(panel.x + PAD + label_w, y, inner_w - label_w, STRIP_H),
    )
}

impl DebugOsd {
    pub fn shown_from_start(shown: bool) -> DebugOsd {
        DebugOsd {
            shown,
            ..DebugOsd::default()
        }
    }

    pub fn frame(&mut self, now: f64, work_ms: f32, interval_ms: f32) {
        self.ui.frame(work_ms, interval_ms);
        self.process.sample(now);
    }

    pub fn log_due(&mut self, now: f64, stats: &PipelineReading) -> Option<String> {
        self.sample_strips(now, stats);
        if self.last_log.is_some_and(|t| now - t < LOG_EVERY_SECS) {
            return None;
        }
        self.last_log = Some(now);
        Some(format!(
            "{} | {}",
            log_line(&self.ui, stats),
            self.process.line()
        ))
    }

    pub fn sample_due(&self, now: f64) -> bool {
        !self.next_strip_sample.is_some_and(|due| now < due)
    }

    pub fn sample_strips(&mut self, now: f64, stats: &PipelineReading) {
        if !self.sample_due(now) {
            return;
        }
        self.next_strip_sample = Some(match self.next_strip_sample {
            Some(due) if now - due < STRIP_SAMPLE_SECS => due + STRIP_SAMPLE_SECS,
            _ => now + STRIP_SAMPLE_SECS,
        });
        for (series, strip) in self.strips.iter_mut().zip(STRIPS) {
            if let Some(v) = strip.sample(stats) {
                series.push(v);
            }
        }
    }

    pub fn strip_values(&self, strip: Strip) -> Vec<f32> {
        let index = STRIPS.iter().position(|s| *s == strip).unwrap_or(0);
        self.strips[index].recent(SPARK_BARS)
    }

    fn shown_strips(&self) -> Vec<(Strip, Vec<f32>)> {
        STRIPS
            .iter()
            .map(|s| (*s, self.strip_values(*s)))
            .filter(|(_, v)| !v.is_empty())
            .collect()
    }

    pub fn lines(&self, stats: Option<&PipelineReading>, wall: &str) -> Vec<String> {
        let mut lines = vec![format!("debug  {wall}")];
        lines.extend(stats_lines(&self.ui, stats));
        if let Some(ms) = self.first_frame_ms {
            lines.push(format!("first frame {ms} ms"));
        }
        lines.push(self.process.line());
        lines
    }

    pub fn paint(
        &self,
        p: &mut Painter,
        lay: &Layout,
        stats: Option<&PipelineReading>,
        wall: &str,
    ) {
        let lines = self.lines(stats, wall);
        let strips = self.shown_strips();
        let r = panel_rect_with(lay, lines.len(), strips.len());
        crate::ui::look().with_accent(Hue::OsdPlate.color()).fill(
            p,
            r,
            10.0,
            glass_bench_ui::Tone::Accent,
            0.72,
        );
        let text_w = r.w - 2.0 * PAD;
        for (i, line) in lines.iter().enumerate() {
            glass_bench_ui::colored_text(
                p,
                (r.x + PAD, r.y + PAD + i as f32 * LINE_H),
                line,
                glass_bench_ui::ColoredText {
                    width: Some(text_w),
                    lines: 1,
                    ..glass_bench_ui::ColoredText::new(
                        TEXT_SIZE,
                        500,
                        Hue::OsdText.color().alpha(0.95),
                    )
                },
            );
        }
        let spark = Rect::new(
            r.x + PAD,
            r.y + PAD + lines.len() as f32 * LINE_H,
            text_w,
            SPARK_H - PAD,
        );
        let values = self.ui.interval_ms.recent(SPARK_BARS);
        let top = values.iter().cloned().fold(50.0f32, f32::max);
        let fractions: Vec<f32> = values.iter().map(|v| (v / top).clamp(0.02, 1.0)).collect();
        glass_bench_ui::bar_columns(
            p,
            Rect::new(
                spark.x,
                spark.y,
                spark.w * fractions.len() as f32 / SPARK_BARS as f32 - 1.0,
                spark.h,
            ),
            &fractions,
            glass_bench_ui::BarColumns {
                gap: 1.0,
                radius: 0.0,
                min_width: 1.0,
            },
            &mut |i| {
                if values[i] > lumina_video_core::metrics::feed::STALL_MS {
                    Hue::Stall.color()
                } else {
                    Hue::Smooth.color()
                }
            },
        );
        for (index, (strip, values)) in strips.iter().enumerate() {
            let (label, bars) = strip_rects(r, lines.len(), index);
            if bars.y + bars.h > r.y + r.h {
                break;
            }
            let now = values.last().copied().unwrap_or(0.0);
            glass_bench_ui::colored_text(
                p,
                (label.x, label.y + (STRIP_H - STRIP_TEXT_SIZE) / 2.0 - 2.0),
                &format!("{} {now:.0}{}", strip.label(), strip.unit()),
                glass_bench_ui::ColoredText {
                    width: Some(label.w),
                    lines: 1,
                    ..glass_bench_ui::ColoredText::new(
                        STRIP_TEXT_SIZE,
                        500,
                        Hue::OsdText.color().alpha(0.8),
                    )
                },
            );
            let fractions = strip_fractions(*strip, values);
            glass_bench_ui::bar_columns(
                p,
                Rect::new(
                    bars.x,
                    bars.y,
                    bars.w * fractions.len() as f32 / SPARK_BARS as f32 - 1.0,
                    bars.h,
                ),
                &fractions,
                glass_bench_ui::BarColumns {
                    gap: 1.0,
                    radius: 0.0,
                    min_width: 1.0,
                },
                &mut |i| {
                    if fractions[i] <= EMPTY_FRACTION {
                        Hue::Stall.color()
                    } else {
                        Hue::Smooth.color()
                    }
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_fits_inside_the_screen_at_tv_4k_and_phone_sizes() {
        let osd = DebugOsd::default();
        let n = osd.lines(Some(&PipelineReading::default()), "12:00").len();
        for (w, h) in [(1920.0, 1080.0), (3840.0, 2160.0), (390.0, 844.0)] {
            let lay = Layout::new(w, h, 0);
            let r = panel_rect(&lay, n);
            assert!(r.x >= 0.0 && r.y >= 0.0, "{w}x{h}: {r:?}");
            assert!(
                r.x + r.w <= lay.w + 0.01 && r.y + r.h <= lay.h + 0.01,
                "{w}x{h}: {r:?} in {}x{}",
                lay.w,
                lay.h
            );
            assert!(r.w > 300.0, "{w}x{h}: {r:?}");
        }
    }

    #[test]
    fn each_buffer_strip_reads_its_own_value_and_skips_what_is_not_reported() {
        let reading = PipelineReading {
            buffer_percent: Some(96),
            audio_health: Some(lumina_video_core::metrics::audio_health::AudioHealth {
                buffer_ms: Some(341),
                ..Default::default()
            }),
            feed: Some(lumina_video_core::metrics::feed::FeedReading {
                sent: 1,
                held_video: 33,
                net_last_second_kb_s: Some(8_000),
                ..Default::default()
            }),
            ..Default::default()
        };
        let got: Vec<_> = STRIPS.iter().map(|s| s.sample(&reading)).collect();
        assert_eq!(got, vec![Some(96.0), Some(341.0), Some(33.0), Some(8.0)]);
        let empty = PipelineReading::default();
        assert!(STRIPS.iter().all(|s| s.sample(&empty).is_none()));
    }

    #[test]
    fn the_strips_take_ten_samples_a_second_whatever_the_frame_rate() {
        let mut osd = DebugOsd::default();
        let reading = PipelineReading {
            buffer_percent: Some(50),
            ..Default::default()
        };
        for frame in 0..120 {
            osd.sample_strips(frame as f64 / 60.0, &reading);
        }
        assert_eq!(osd.strip_values(Strip::ReadAhead).len(), 20);
        assert!(osd.strip_values(Strip::AudioBuffer).is_empty());
        let mut slow = DebugOsd::default();
        for frame in 0..48 {
            slow.sample_strips(frame as f64 / 24.0, &reading);
        }
        assert_eq!(slow.strip_values(Strip::ReadAhead).len(), 20);
        slow.sample_strips(60.0, &reading);
        slow.sample_strips(60.01, &reading);
        assert_eq!(
            slow.strip_values(Strip::ReadAhead).len(),
            21,
            "a long gap is one sample, not a burst"
        );
    }

    #[test]
    fn read_ahead_is_drawn_against_full_and_the_others_against_their_own_peak() {
        assert_eq!(
            strip_fractions(Strip::ReadAhead, &[50.0, 100.0]),
            vec![0.5, 1.0]
        );
        assert_eq!(
            strip_fractions(Strip::AudioBuffer, &[170.0, 340.0]),
            vec![0.5, 1.0]
        );
        assert_eq!(
            strip_fractions(Strip::VideoHeld, &[0.0, 8.0]),
            vec![0.02, 1.0]
        );
        assert_eq!(strip_top(Strip::VideoHeld, &[]), 1.0);
    }

    #[test]
    fn the_strips_sit_under_the_frame_graph_inside_the_panel_at_every_size() {
        let lines = 8;
        for (w, h) in [(1920.0, 1080.0), (3840.0, 2160.0), (390.0, 844.0)] {
            let lay = Layout::new(w, h, 0);
            let panel = panel_rect_with(&lay, lines, STRIPS.len());
            assert!(
                panel.y + panel.h <= lay.h + 0.01 && panel.x >= 0.0,
                "{w}x{h}: {panel:?}"
            );
            let mut last_bottom = panel.y + PAD + lines as f32 * LINE_H + SPARK_H - 0.01;
            for index in 0..STRIPS.len() {
                let (label, bars) = strip_rects(panel, lines, index);
                assert!(label.y >= last_bottom, "{w}x{h}: strip {index} overlaps");
                assert!(
                    label.w >= 100.0 && bars.w >= 100.0,
                    "{w}x{h}: {label:?} {bars:?}"
                );
                assert!(
                    label.x + label.w <= bars.x + 0.01,
                    "{w}x{h}: label over bars"
                );
                assert!(bars.x + bars.w <= panel.x + panel.w - PAD + 0.01, "{w}x{h}");
                assert!(
                    bars.y + bars.h <= panel.y + panel.h + 0.01,
                    "{w}x{h}: cut off"
                );
                last_bottom = bars.y + bars.h;
            }
        }
    }

    #[test]
    fn the_metrics_log_comes_once_a_second() {
        let mut osd = DebugOsd::default();
        let s = PipelineReading::default();
        let lines: Vec<_> = (0..50)
            .filter_map(|i| osd.log_due(i as f64 * 0.1, &s))
            .collect();
        assert_eq!(lines.len(), 5);
    }
}
