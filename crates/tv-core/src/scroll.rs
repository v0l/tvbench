pub const ANCHOR: f32 = 0.38;

pub fn scroll_target(
    content_height: f32,
    view_height: f32,
    focused_top: f32,
    focused_height: f32,
    anchor: f32,
) -> f32 {
    let max = (content_height - view_height).max(0.0);
    if max <= 0.0 || view_height <= 0.0 {
        return 0.0;
    }
    let top = focused_top.max(0.0);
    let height = focused_height.max(0.0);
    if height >= view_height {
        return top.min(max);
    }
    let anchored = top + height * 0.5 - anchor.clamp(0.0, 1.0) * view_height;
    let lowest = top + height - view_height;
    anchored.clamp(lowest, top).clamp(0.0, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: f32 = ANCHOR;

    #[test]
    fn the_table() {
        let cases: [(f32, f32, f32, f32, f32); 9] = [
            (500.0, 1000.0, 400.0, 100.0, 0.0),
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
            let got = scroll_target(content, view, top, h, A);
            assert!(
                (got - want).abs() < 0.01,
                "content {content} view {view} top {top} h {h}: got {got}, want {want}"
            );
        }
    }

    #[test]
    fn a_tall_row_aligns_its_top() {
        assert_eq!(scroll_target(5000.0, 1000.0, 1200.0, 1400.0, A), 1200.0);
    }

    #[test]
    fn a_larger_anchor_puts_the_row_lower() {
        let a = scroll_target(5000.0, 1000.0, 2000.0, 100.0, 0.3);
        let b = scroll_target(5000.0, 1000.0, 2000.0, 100.0, 0.6);
        assert!(a > b);
    }

    #[test]
    fn the_focused_row_sits_on_the_anchor_line_mid_list() {
        let off = scroll_target(9000.0, 1000.0, 4000.0, 200.0, A);
        let centre = 4000.0 + 100.0 - off;
        assert!((centre / 1000.0 - A).abs() < 0.001);
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f32) / (1u64 << 31) as f32
        }
    }

    #[test]
    fn the_focused_row_is_always_inside_the_view_and_offset_is_monotone() {
        let mut rng = Rng(7);
        for _ in 0..400 {
            let view = 100.0 + rng.next() * 2000.0;
            let anchor = rng.next();
            let n = 1 + (rng.next() * 40.0) as usize;
            let heights: Vec<f32> = (0..n).map(|_| 20.0 + rng.next() * view * 0.8).collect();
            let gap = rng.next() * 40.0;
            let content: f32 = heights.iter().sum::<f32>() + gap * n as f32;
            let mut top = 0.0;
            let mut prev = f32::MIN;
            for h in &heights {
                let off = scroll_target(content, view, top, *h, anchor);
                assert!(off >= 0.0 && off <= (content - view).max(0.0) + 0.001);
                if content > view {
                    assert!(top - off >= -0.01, "top above view");
                    assert!(top + h - off <= view + 0.01, "bottom below view");
                }
                assert!(off >= prev - 0.001, "not monotone");
                prev = off;
                top += h + gap;
            }
        }
    }
}
