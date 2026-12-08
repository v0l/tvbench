#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub factor: f32,
    pub width_dp: f32,
    pub height_dp: f32,
}

impl Scale {
    pub fn fit(window_w: f32, window_h: f32, design_h: f32, min_w: f32) -> Scale {
        let window_w = window_w.max(1.0);
        let window_h = window_h.max(1.0);
        let factor = (window_h / design_h).min(window_w / min_w);
        Scale {
            factor,
            width_dp: window_w / factor,
            height_dp: window_h / factor,
        }
    }

    pub fn px(&self, dp: f32) -> f32 {
        dp * self.factor
    }

    pub fn dp(&self, px: f32) -> f32 {
        px / self.factor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESIGN_H: f32 = 1080.0;
    const MIN_W: f32 = 1500.0;

    #[test]
    fn the_design_canvas_is_one_to_one() {
        let s = Scale::fit(1920.0, 1080.0, DESIGN_H, MIN_W);
        assert_eq!(s.factor, 1.0);
        assert_eq!(s.px(96.0), 96.0);
    }

    #[test]
    fn four_k_doubles_and_720p_shrinks() {
        let k = Scale::fit(3840.0, 2160.0, DESIGN_H, MIN_W);
        assert_eq!(k.factor, 2.0);
        assert_eq!(k.width_dp, 1920.0);
        let hd = Scale::fit(1280.0, 720.0, DESIGN_H, MIN_W);
        assert!((hd.factor - 720.0 / 1080.0).abs() < 1e-6);
    }

    #[test]
    fn a_portrait_phone_is_limited_by_its_width() {
        let s = Scale::fit(1080.0, 1920.0, DESIGN_H, MIN_W);
        assert!((s.factor - 0.72).abs() < 1e-6);
        assert!(s.height_dp > DESIGN_H);
        assert!((s.dp(s.px(10.0)) - 10.0).abs() < 1e-5);
    }
}
