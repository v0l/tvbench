pub const ANCHOR: f32 = 0.38;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollSpec {
    pub content_height: f32,
    pub view_height: f32,
    pub anchor: f32,
    pub top_clearance: f32,
    pub end_room: f32,
    pub scroll_when_short: bool,
}

impl ScrollSpec {
    pub fn new(content_height: f32, view_height: f32, anchor: f32) -> ScrollSpec {
        ScrollSpec {
            content_height,
            view_height,
            anchor,
            top_clearance: 0.0,
            end_room: 0.0,
            scroll_when_short: false,
        }
    }

    pub fn end_at_anchor(self) -> ScrollSpec {
        let anchor = self.anchor.clamp(0.0, 1.0);
        let room = self.view_height * (1.0 - anchor);
        self.end_room(room)
    }

    pub fn extent(&self) -> f32 {
        self.view_height + self.max_offset()
    }

    pub fn clearance(mut self, top_clearance: f32) -> ScrollSpec {
        self.top_clearance = top_clearance.max(0.0);
        self
    }

    pub fn end_room(mut self, end_room: f32) -> ScrollSpec {
        self.end_room = end_room.max(0.0);
        self
    }

    pub fn last_row(mut self, top: f32, height: f32) -> ScrollSpec {
        let centre = top + height.max(0.0) * 0.5;
        let needed =
            centre - self.anchor * self.view_height - (self.content_height - self.view_height);
        self.end_room = needed.max(0.0);
        self
    }

    pub fn scroll_when_short(mut self) -> ScrollSpec {
        self.scroll_when_short = true;
        self
    }

    pub fn max_offset(&self) -> f32 {
        glass_bench_core::scroll::ScrollInsets {
            leading: self.top_clearance,
            trailing: self.end_room,
            end_room_when_short: self.scroll_when_short,
        }
        .max(self.content_height, self.view_height)
    }
}

pub fn scroll_target(spec: &ScrollSpec, focused_top: f32, focused_height: f32) -> f32 {
    let view = spec.view_height;
    if spec.max_offset() <= 0.0 || view <= 0.0 {
        return 0.0;
    }
    let insets = glass_bench_core::scroll::ScrollInsets {
        leading: spec.top_clearance,
        trailing: spec.end_room,
        end_room_when_short: spec.scroll_when_short,
    };
    glass_bench_core::scroll::ScrollTarget::new(spec.anchor).offset_for_insets(
        focused_top.max(0.0),
        focused_height.max(0.0),
        spec.content_height,
        view,
        insets,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: f32 = ANCHOR;

    fn target(content: f32, view: f32, top: f32, h: f32) -> f32 {
        scroll_target(&ScrollSpec::new(content, view, A), top, h)
    }

    #[test]
    fn the_table() {
        let cases: [(f32, f32, f32, f32, f32); 10] = [
            (500.0, 1000.0, 400.0, 100.0, 0.0),
            (1000.0, 1000.0, 900.0, 100.0, 0.0),
            (3000.0, 1000.0, 0.0, 200.0, 0.0),
            (3000.0, 1000.0, 200.0, 200.0, 0.0),
            (3000.0, 1000.0, 1000.0, 200.0, 1000.0 + 100.0 - 380.0),
            (3000.0, 1000.0, 2800.0, 200.0, 2000.0),
            (3000.0, 1000.0, 2000.0, 1500.0, 2000.0),
            (3000.0, 1000.0, 2900.0, 100.0, 2000.0),
            (3000.0, 1000.0, 1500.0, 100.0, 1500.0 + 50.0 - 380.0),
            (3000.0, 0.0, 1500.0, 100.0, 0.0),
        ];
        for (content, view, top, h, want) in cases {
            let got = target(content, view, top, h);
            assert!(
                (got - want).abs() < 0.01,
                "content {content} view {view} top {top} h {h}: got {got}, want {want}"
            );
        }
    }

    #[test]
    fn a_list_that_fits_never_scrolls() {
        for top in [0.0, 300.0, 700.0, 960.0] {
            assert_eq!(target(1000.0, 1000.0, top, 40.0), 0.0);
        }
    }

    #[test]
    fn a_tall_row_aligns_its_top() {
        assert_eq!(target(5000.0, 1000.0, 1200.0, 1400.0), 1200.0);
    }

    #[test]
    fn a_larger_anchor_puts_the_row_lower() {
        let a = scroll_target(&ScrollSpec::new(5000.0, 1000.0, 0.3), 2000.0, 100.0);
        let b = scroll_target(&ScrollSpec::new(5000.0, 1000.0, 0.6), 2000.0, 100.0);
        assert!(a > b);
    }

    #[test]
    fn the_focused_row_sits_on_the_anchor_line_mid_list() {
        let off = target(9000.0, 1000.0, 4000.0, 200.0);
        let centre = 4000.0 + 100.0 - off;
        assert!((centre / 1000.0 - A).abs() < 0.001);
    }

    #[test]
    fn top_clearance_keeps_room_above_the_focused_row() {
        let spec = ScrollSpec::new(9000.0, 1000.0, 0.05).clearance(120.0);
        let off = scroll_target(&spec, 4000.0, 100.0);
        assert!((4000.0 - off - 120.0).abs() < 0.01);
        let at_start = scroll_target(&spec, 50.0, 100.0);
        assert_eq!(at_start, 0.0);
    }

    #[test]
    fn end_room_lets_the_last_row_reach_the_anchor() {
        let plain = ScrollSpec::new(2000.0, 1000.0, A);
        let roomy = plain.end_room(600.0);
        let stop = scroll_target(&plain, 1700.0, 300.0);
        let reach = scroll_target(&roomy, 1700.0, 300.0);
        assert_eq!(stop, 1000.0);
        assert!(((1700.0 + 150.0 - reach) / 1000.0 - A).abs() < 0.001);
    }

    #[test]
    fn a_screen_list_puts_every_row_on_the_anchor_line_and_never_scrolls_when_it_fits() {
        for view in [720.0, 1080.0, 1856.0] {
            for rows in [2usize, 3, 5, 12, 40] {
                let pitch = 470.0;
                let h = 380.0;
                let content = 700.0 + rows as f32 * pitch + 40.0;
                let spec = ScrollSpec::new(content, view, A).end_at_anchor();
                assert!((spec.extent() - spec.max_offset() - view).abs() < 0.01);
                for r in 0..rows {
                    let top = 700.0 + r as f32 * pitch;
                    let off = scroll_target(&spec, top, h);
                    let centre = (top + h * 0.5 - off) / view;
                    if content <= view {
                        assert_eq!(off, 0.0);
                    } else if top + h * 0.5 >= A * view {
                        assert!(
                            (centre - A).abs() < 0.001,
                            "view {view} rows {rows} row {r}: {centre}"
                        );
                    } else {
                        assert_eq!(off, 0.0);
                    }
                }
            }
        }
    }

    #[test]
    fn a_list_that_fits_has_no_end_room() {
        let spec = ScrollSpec::new(900.0, 1000.0, A).end_at_anchor();
        assert_eq!(spec.max_offset(), 0.0);
        assert_eq!(spec.extent(), 1000.0);
    }

    #[test]
    fn a_short_list_that_scrolls_when_short_still_reaches_the_line() {
        let spec = ScrollSpec::new(900.0, 1000.0, A)
            .end_at_anchor()
            .scroll_when_short();
        let off = scroll_target(&spec, 700.0, 160.0);
        assert!(((780.0 - off) / 1000.0 - A).abs() < 0.001);
        assert_eq!(scroll_target(&spec, 100.0, 160.0), 0.0);
    }

    #[test]
    fn the_last_row_stops_on_the_line_and_no_further() {
        let spec = ScrollSpec::new(5040.0, 1000.0, A)
            .end_at_anchor()
            .last_row(4800.0, 200.0);
        let off = scroll_target(&spec, 4800.0, 200.0);
        assert!(((4900.0 - off) / 1000.0 - A).abs() < 0.001);
        assert!((spec.max_offset() - off).abs() < 0.001);
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f32) / (1u64 << 31) as f32
        }
    }

    #[test]
    fn the_focused_row_is_always_inside_the_view_and_offset_is_monotone() {
        let mut rng = Rng(7);
        for _ in 0..600 {
            let view = 100.0 + rng.next() * 2000.0;
            let anchor = rng.next();
            let clearance = if rng.next() < 0.5 {
                0.0
            } else {
                rng.next() * view * 0.2
            };
            let n = 1 + (rng.next() * 40.0) as usize;
            let heights: Vec<f32> = (0..n).map(|_| 20.0 + rng.next() * view * 0.6).collect();
            let gap = rng.next() * 40.0;
            let content: f32 = heights.iter().sum::<f32>() + gap * n as f32;
            let spec = ScrollSpec::new(content, view, anchor).clearance(clearance);
            let mut top = 0.0;
            let mut prev = f32::MIN;
            for h in &heights {
                let off = scroll_target(&spec, top, *h);
                assert!(off >= 0.0 && off <= spec.max_offset() + 0.001);
                if content > view {
                    assert!(top - off >= -0.01, "top above view");
                    assert!(top + h - off <= view + 0.01, "bottom below view");
                    assert!(off <= 0.001 || top - off >= clearance - 0.01, "clearance");
                } else {
                    assert_eq!(off, 0.0);
                }
                assert!(off >= prev - 0.001, "not monotone");
                prev = off;
                top += h + gap;
            }
        }
    }
}
