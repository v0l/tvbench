use glass_bench_render::Painter;
use tv_core::geom::Rect;

use crate::layout::Layout;
use crate::play_metrics::{UiMeter, log_line, stats_lines};
use crate::player::PipelineReading;
use crate::theme::Hue;

pub const LOG_EVERY_SECS: f64 = 1.0;
const MARGIN: f32 = 24.0;
const MAX_W: f32 = 980.0;
const PAD: f32 = 14.0;
const LINE_H: f32 = 28.0;
const TEXT_SIZE: f32 = 20.0;
const SPARK_H: f32 = 56.0;
const SPARK_BARS: usize = 120;

#[derive(Default)]
pub struct DebugOsd {
    pub shown: bool,
    pub ui: UiMeter,
    last_log: Option<f64>,
}

pub fn panel_rect(lay: &Layout, lines: usize) -> Rect {
    let w = (lay.w - 2.0 * MARGIN).clamp(0.0, MAX_W);
    let h = 2.0 * PAD + lines as f32 * LINE_H + SPARK_H;
    Rect::new(lay.w - MARGIN - w, MARGIN, w, h.min(lay.h - 2.0 * MARGIN))
}

impl DebugOsd {
    pub fn shown_from_start(shown: bool) -> DebugOsd {
        DebugOsd {
            shown,
            ..DebugOsd::default()
        }
    }

    pub fn frame(&mut self, _now: f64, work_ms: f32, interval_ms: f32) {
        self.ui.frame(work_ms, interval_ms);
    }

    pub fn log_due(&mut self, now: f64, stats: &PipelineReading) -> Option<String> {
        if self.last_log.is_some_and(|t| now - t < LOG_EVERY_SECS) {
            return None;
        }
        self.last_log = Some(now);
        Some(log_line(&self.ui, stats))
    }

    pub fn lines(&self, stats: Option<&PipelineReading>, wall: &str) -> Vec<String> {
        let mut lines = vec![format!("debug  {wall}")];
        lines.extend(stats_lines(&self.ui, stats));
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
        let r = panel_rect(lay, lines.len());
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
                if values[i] > crate::play_metrics::STALL_MS {
                    Hue::Stall.color()
                } else {
                    Hue::Smooth.color()
                }
            },
        );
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
    fn the_metrics_log_comes_once_a_second() {
        let mut osd = DebugOsd::default();
        let s = PipelineReading::default();
        let lines: Vec<_> = (0..50)
            .filter_map(|i| osd.log_due(i as f64 * 0.1, &s))
            .collect();
        assert_eq!(lines.len(), 5);
    }
}
