use glass_bench_core::geom::Rect;

pub const DESIGN_H: f32 = 1080.0;
pub const MIN_W: f32 = 1500.0;
pub const MARGIN: f32 = 96.0;
pub const COLUMN_MAX: f32 = 1728.0;
pub const GRID_GUTTER: f32 = 16.0;
pub const SMALLEST_GRID_TEXT: f32 = 19.0;
pub const GRID_MIN_COL_W: f32 =
    crate::live_paint::CHANNEL_COL + GRID_GUTTER + crate::live_paint::PX_PER_HOUR;
const ROWS_TOP: f32 = 700.0;
const ROWS_BOTTOM: f32 = 380.0;

pub const PHONE_SHORT_SIDE_DP: f32 = 500.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ScreenFacts {
    pub density: f32,
    pub safe: [f32; 4],
}

impl Default for ScreenFacts {
    fn default() -> Self {
        ScreenFacts {
            density: 1.0,
            safe: [0.0; 4],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PhoneScreen {
    pub width: f32,
    pub height: f32,
    pub density: f32,
    pub safe: [f32; 4],
}

impl ScreenFacts {
    pub fn new(density: f32, safe: [f32; 4]) -> ScreenFacts {
        let density = if density.is_finite() && density > 0.0 {
            density
        } else {
            1.0
        };
        ScreenFacts { density, safe }
    }

    pub fn phone(&self, window_w: f32, window_h: f32) -> Option<PhoneScreen> {
        let (width, height) = (window_w / self.density, window_h / self.density);
        (width.min(height) < PHONE_SHORT_SIDE_DP).then_some(PhoneScreen {
            width,
            height,
            density: self.density,
            safe: self.safe,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    pub w: f32,
    pub h: f32,
    pub scale: f32,
    pub overscan: f32,
    pub full: Rect,
}

impl Layout {
    pub fn new(window_w: f32, window_h: f32, overscan_percent: u32) -> Layout {
        let window_w = window_w.max(1.0);
        let window_h = window_h.max(1.0);
        let scale = (window_h / DESIGN_H).min(window_w / MIN_W);
        let w = window_w / scale;
        let h = window_h / scale;
        let m = (overscan_percent as f32 * 0.01).clamp(0.0, 0.2);
        let k = 1.0 / (1.0 - 2.0 * m);
        let full = Rect::new(w * 0.5 - w * k * 0.5, h * 0.5 - h * k * 0.5, w * k, h * k);
        Layout {
            w,
            h,
            scale,
            overscan: m,
            full,
        }
    }

    pub fn design() -> Layout {
        Layout::new(1920.0, 1080.0, 0)
    }

    pub fn content_scale(&self) -> f32 {
        1.0 - self.overscan * 2.0
    }

    pub fn left(&self) -> f32 {
        MARGIN
    }

    pub fn right(&self) -> f32 {
        self.w - MARGIN
    }

    pub fn col_w(&self) -> f32 {
        (self.w - MARGIN * 2.0).min(COLUMN_MAX)
    }

    pub fn col_x(&self) -> f32 {
        (self.w - self.col_w()) * 0.5
    }

    pub fn col_right(&self) -> f32 {
        self.col_x() + self.col_w()
    }

    pub fn stacked(&self) -> bool {
        self.col_w() * self.scale < GRID_MIN_COL_W
    }

    pub fn vshift(&self) -> f32 {
        ((self.h - DESIGN_H) * 0.25).max(0.0)
    }

    pub fn rows_fit(&self) -> usize {
        let room = self.h - ROWS_BOTTOM - ROWS_TOP;
        (room / crate::view_home::ROW_PITCH).floor().max(0.0) as usize + 1
    }

    pub fn anchor_within(&self, top: f32, height: f32) -> f32 {
        let anchor = crate::ui::scroll_anchor();
        if height <= 0.0 {
            return anchor;
        }
        ((anchor * self.h - top) / height).clamp(0.0, 1.0)
    }

    pub fn rows_base(&self) -> f32 {
        self.h - ROWS_BOTTOM - (self.rows_fit() - 1) as f32 * crate::view_home::ROW_PITCH
    }

    pub fn hero_dy(&self) -> f32 {
        (self.rows_base() - ROWS_TOP) * 0.5
    }

    pub fn poster_cols(&self, card: f32, pitch: f32) -> usize {
        (((self.col_w() - card) / pitch).floor() as usize + 1).clamp(3, 14)
    }

    pub fn grid_cols(&self, pitch: f32, card: f32) -> usize {
        (((self.right() - self.left() - card) / pitch).floor() as usize + 1).max(1)
    }
}

pub fn phone_of(lay: &Layout, screen: &ScreenFacts) -> Option<PhoneScreen> {
    screen.phone(lay.w * lay.scale, lay.h * lay.scale)
}

pub fn parse_size(s: &str) -> Option<(f32, f32)> {
    let (w, h) = s.split_once('x')?;
    let (w, h) = (w.parse::<f32>().ok()?, h.parse::<f32>().ok()?);
    (w >= 160.0 && h >= 160.0).then_some((w, h))
}

impl Default for Layout {
    fn default() -> Self {
        Layout::design()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_parse_from_arguments() {
        assert_eq!(parse_size("5120x1440"), Some((5120.0, 1440.0)));
        assert_eq!(parse_size("1080"), None);
        assert_eq!(parse_size("axb"), None);
    }

    #[test]
    fn design_window_is_the_design_canvas() {
        let l = Layout::new(1920.0, 1080.0, 0);
        assert_eq!((l.w, l.h, l.scale), (1920.0, 1080.0, 1.0));
        let l = Layout::new(1280.0, 720.0, 0);
        assert!((l.w - 1920.0).abs() < 0.01 && (l.h - 1080.0).abs() < 0.01);
        let l = Layout::new(3840.0, 2160.0, 0);
        assert!((l.w - 1920.0).abs() < 0.01);
    }

    #[test]
    fn ultrawide_keeps_height_and_widens() {
        let l = Layout::new(5120.0, 1440.0, 0);
        assert!((l.h - 1080.0).abs() < 0.01);
        assert!((l.w - 3840.0).abs() < 0.01);
        assert!((l.col_w() - COLUMN_MAX).abs() < 0.01);
        assert!((l.col_x() - 1056.0).abs() < 0.01);
    }

    #[test]
    fn portrait_keeps_the_minimum_width_and_grows_tall() {
        let l = Layout::new(1080.0, 1920.0, 0);
        assert!((l.w - MIN_W).abs() < 0.01);
        assert!(l.h > 2500.0);
        assert!(!l.stacked());
        assert!(l.vshift() > 300.0);
    }

    #[test]
    fn the_stacked_layout_is_for_phones_and_the_grid_for_every_desktop_window() {
        let table: [(f32, f32, bool); 13] = [
            (360.0, 800.0, true),
            (390.0, 844.0, true),
            (412.0, 900.0, true),
            (600.0, 960.0, true),
            (768.0, 1024.0, true),
            (900.0, 1200.0, true),
            (1024.0, 768.0, false),
            (1278.0, 1394.0, false),
            (1280.0, 720.0, false),
            (1920.0, 1080.0, false),
            (3840.0, 2160.0, false),
            (1080.0, 1920.0, false),
            (5120.0, 1440.0, false),
        ];
        for (w, h, stacked) in table {
            let l = Layout::new(w, h, 0);
            println!(
                "STACKED {w}x{h}: {} column {:.0} px on screen (grid needs {:.0}) smallest grid text {:.1} px",
                l.stacked(),
                l.col_w() * l.scale,
                GRID_MIN_COL_W,
                SMALLEST_GRID_TEXT * l.scale
            );
            assert_eq!(l.stacked(), stacked, "{w}x{h}");
            if !stacked {
                assert!(l.col_w() * l.scale >= GRID_MIN_COL_W, "{w}x{h}");
            }
        }
    }

    #[test]
    fn overscan_bleed_covers_the_window() {
        let l = Layout::new(1920.0, 1080.0, 5);
        let s = l.content_scale();
        let covered = l.full.scale_about_center(s);
        assert!(covered.x <= 0.01 && covered.y <= 0.01);
        assert!(covered.right() >= l.w - 0.01 && covered.bottom() >= l.h - 0.01);
    }

    #[test]
    fn rows_base_matches_design_and_shows_more_rows_when_tall() {
        assert_eq!(Layout::design().rows_base(), 700.0);
        assert_eq!(Layout::design().rows_fit(), 1);
        let l = Layout::new(1080.0, 1920.0, 0);
        assert!(l.rows_fit() >= 3);
        assert!(l.rows_base() >= 700.0 && l.rows_base() < 700.0 + 420.0);
    }

    #[test]
    fn grid_columns_follow_the_width() {
        assert_eq!(Layout::design().grid_cols(244.0, 208.0), 7);
        assert!(Layout::new(5120.0, 1440.0, 0).grid_cols(244.0, 208.0) > 14);
    }
}
